//! The app side of MCP session approval (FR-MCP-02): a per-user named pipe (Windows) or socket (macOS) where each `heapai mcp`
//! session says hello once, the user picks a scope or denies, and the decision is audited.

use privacy::audit::{AuditEvent, AuditKind, Channel, audit_global};
use privacy::gate::{Decision, Hello, MAX_LINE, Scope};
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

/// Prompts the UI is showing, waiting for `mcp_decide`.
#[derive(Default)]
pub struct Pending {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Option<Scope>>>>,
}

impl Pending {
    pub fn answer(&self, id: u64, scope: Option<Scope>) {
        if let Some(tx) = self.waiting.lock().unwrap().remove(&id) {
            let _ = tx.send(scope);
        }
    }
}

#[derive(Clone, Serialize)]
struct ApprovalRequest {
    id: u64,
    /// Self-declared by the agent; the UI says it can be spoofed.
    client: String,
    client_version: String,
    pid: u32,
}

const ANSWER_WITHIN: Duration = Duration::from_secs(120);

/// One connection: read the hello, get a decision, write it back. Bad or slow hellos get nothing.
pub async fn handle<S, F>(s: S, decide: impl FnOnce(Hello) -> F) -> Option<Option<Scope>>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: Future<Output = Option<Scope>>,
{
    let mut s = BufReader::new(s);
    let mut line = String::new();
    let mut capped = (&mut s).take(MAX_LINE as u64);
    tokio::time::timeout(Duration::from_secs(10), capped.read_line(&mut line))
        .await
        .ok()?
        .ok()?;
    let hello: Hello = serde_json::from_str(line.trim()).ok()?;
    let scope = decide(hello).await;
    let mut out = serde_json::to_string(&Decision { scope }).ok()?;
    out.push('\n');
    s.get_mut().write_all(out.as_bytes()).await.ok()?;
    Some(scope)
}

fn short(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

/// Ask the user. No answer in time is a denial, and so is a decision that cannot be audited.
async fn decide(app: &AppHandle, hello: Hello) -> Option<Scope> {
    let pending = app.state::<Pending>();
    let id = pending.next.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    pending.waiting.lock().unwrap().insert(id, tx);
    let req = ApprovalRequest {
        id,
        client: short(&hello.client, 100),
        client_version: short(&hello.client_version, 40),
        pid: hello.pid,
    };
    let mut scope = None;
    if app.emit("mcp-approval", req.clone()).is_ok() {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
        }
        scope = tokio::time::timeout(ANSWER_WITHIN, rx)
            .await
            .ok()
            .and_then(Result::ok)
            .flatten();
    }
    pending.waiting.lock().unwrap().remove(&id);
    let _ = app.emit("mcp-approval-closed", id);
    let ev = AuditEvent {
        kind: AuditKind::Approval,
        channel: Some(Channel::Mcp),
        target: req.client,
        bytes: 0,
        masked_count: 0,
        reasons: vec![],
        detail: serde_json::json!({ "session": short(&hello.session, 64), "client_version": req.client_version, "pid": req.pid, "scope": scope })
            .to_string(),
    };
    match audit_global(&privacy::workspace::root(), &ev) {
        Ok(()) => scope,
        Err(e) => {
            eprintln!("MCP approval not audited, so denied: {e}");
            None
        }
    }
}

/// Serve the approval pipe for the life of the app. `first_pipe_instance` fails if anyone already owns the name.
#[cfg(windows)]
pub async fn serve(app: AppHandle) {
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = privacy::gate::pipe_name();
    let make = |first: bool| {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create(&name)
    };
    let mut server = match make(true) {
        Ok(s) => s,
        Err(e) => {
            // Someone else holds the name (another instance, or another account squatting it):
            // heapai refuses a pipe owned by another account, so MCP sessions get no approval.
            eprintln!("MCP approval pipe unavailable, MCP sessions cannot be approved: {e}");
            return;
        }
    };
    loop {
        let connected = server.connect().await;
        // A fresh instance before handling, so the next session can connect while this one waits for the user.
        let next = match make(false) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("MCP approval pipe stopped: {e}");
                return;
            }
        };
        let conn = std::mem::replace(&mut server, next);
        if connected.is_ok() {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                handle(conn, |h| decide(&app, h)).await;
            });
        }
    }
}

/// Serve the approval socket for the life of the app.
#[cfg(unix)]
pub async fn serve(app: AppHandle) {
    let listener = match bind_socket(&privacy::gate::socket_path()).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("MCP approval socket unavailable, MCP sessions cannot be approved: {e}");
            return;
        }
    };
    loop {
        match listener.accept().await {
            Ok((conn, _)) => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    handle(conn, |h| decide(&app, h)).await;
                });
            }
            // Transient (e.g. out of file descriptors): back off instead of spinning.
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

/// Binds in a 0700 directory, so no other account can connect or squat the name. Refuses while another
/// instance is serving; a socket file left behind by a crash is replaced.
#[cfg(unix)]
async fn bind_socket(path: &std::path::Path) -> std::io::Result<tokio::net::UnixListener> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = path.parent().unwrap_or(path);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    if tokio::net::UnixStream::connect(path).await.is_ok() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            "another Heap-Analyzer AI is already serving approvals",
        ));
    }
    let _ = std::fs::remove_file(path);
    tokio::net::UnixListener::bind(path)
}

#[cfg(not(any(windows, unix)))]
pub async fn serve(_: AppHandle) {}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    async fn agent_sends(
        line: &'static [u8],
        scope: Option<Scope>,
    ) -> (Option<Option<Scope>>, String) {
        let (mut agent, app) = duplex(8192);
        let server = tokio::spawn(handle(app, move |_| async move { scope }));
        agent.write_all(line).await.unwrap();
        let mut back = String::new();
        let _ = BufReader::new(&mut agent).read_line(&mut back).await;
        (server.await.unwrap(), back)
    }

    #[tokio::test]
    async fn a_hello_gets_the_users_decision() {
        let hello = br#"{"session":"s","client":"c","client_version":"1","pid":3}
"#;
        let (r, back) = agent_sends(hello, Some(Scope::Summaries)).await;
        assert_eq!(r, Some(Some(Scope::Summaries)));
        assert_eq!(back.trim(), r#"{"scope":"summaries"}"#);
        assert_eq!(agent_sends(hello, None).await.1.trim(), r#"{"scope":null}"#);
    }

    #[tokio::test]
    async fn a_bad_hello_gets_no_decision() {
        assert_eq!(
            agent_sends(b"not json\n", Some(Scope::Redacted)).await,
            (None, String::new())
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_socket_is_private_single_instance_and_survives_a_crash() {
        use std::os::unix::fs::PermissionsExt;
        // Short: macOS caps socket paths at 104 bytes and its temp dir is long.
        let dir = std::env::temp_dir().join(format!("hai{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("ipc").join("mcp.sock");
        let first = bind_socket(&path).await.unwrap();
        let mode = std::fs::metadata(dir.join("ipc"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
        let second = bind_socket(&path).await.unwrap_err();
        assert_eq!(second.kind(), std::io::ErrorKind::AddrInUse);
        drop(first); // the file stays behind, as after a crash
        assert!(path.exists());
        let _again = bind_socket(&path).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn answering_an_unknown_prompt_is_harmless() {
        Pending::default().answer(42, Some(Scope::Redacted));
    }
}
