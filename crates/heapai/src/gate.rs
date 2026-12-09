//! Asks the running app to approve this MCP session (FR-MCP-02).

use privacy::gate::{Decision, Hello, MAX_LINE, Scope};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

pub const NO_APP: &str =
    "This MCP session needs approval in the Heap-Analyzer AI app. Open the app, then retry.";

#[cfg(any(windows, unix))]
pub const NOT_OURS: &str = "The MCP approval pipe is served by a process of another user account, so this session is not approved. Close other users' Heap-Analyzer AI and restart yours.";

/// `Ok` is the user's decision (`None` = denied) and holds for the session; `Err` means nobody decided, so ask again later.
#[cfg(windows)]
pub async fn ask(hello: &Hello) -> Result<Option<Scope>, String> {
    use std::os::windows::io::AsRawHandle;
    let pipe = tokio::net::windows::named_pipe::ClientOptions::new()
        .open(privacy::gate::pipe_name())
        .map_err(|_| NO_APP.to_string())?;
    // Pipe names are machine-wide: another account could create ours first and answer "approved".
    if !owner::same_user(pipe.as_raw_handle()) {
        return Err(NOT_OURS.to_string());
    }
    exchange(pipe, hello).await
}

#[cfg(windows)]
mod owner {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetLengthSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    /// True only when the pipe's server process runs as the same account as this process.
    /// Any failure (e.g. no access to another user's process) counts as "not ours".
    pub fn same_user(pipe: *mut c_void) -> bool {
        let mut pid = 0u32;
        // SAFETY: `pipe` is a live client handle owned by the caller; every handle opened here is closed.
        unsafe {
            if GetNamedPipeServerProcessId(pipe as HANDLE, &mut pid) == 0 {
                return false;
            }
            let server = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if server.is_null() {
                return false;
            }
            let theirs = user_sid(server);
            CloseHandle(server);
            theirs.is_some() && theirs == user_sid(GetCurrentProcess())
        }
    }

    /// The process's user SID as bytes.
    unsafe fn user_sid(process: HANDLE) -> Option<Vec<u8>> {
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: plain Win32 calls on a process handle the caller keeps open.
        unsafe {
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            // u64 storage keeps TOKEN_USER aligned; 512 bytes fits any SID.
            let mut buf = [0u64; 64];
            let mut len = 0u32;
            let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), 512, &mut len);
            CloseHandle(token);
            if ok == 0 {
                return None;
            }
            let sid = (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let n = GetLengthSid(sid) as usize;
            Some(std::slice::from_raw_parts(sid.cast::<u8>(), n).to_vec())
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn own_process_has_a_user_sid() {
            // SAFETY: the current-process pseudo handle needs no closing.
            let sid = unsafe {
                super::user_sid(windows_sys::Win32::System::Threading::GetCurrentProcess())
            };
            assert!(sid.is_some_and(|s| s.len() >= 8));
        }

        #[tokio::test]
        async fn a_pipe_served_by_this_account_passes() {
            use std::os::windows::io::AsRawHandle;
            use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
            let name = format!(r"\\.\pipe\heapai-owner-test-{}", std::process::id());
            let _server = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&name)
                .unwrap();
            let client = ClientOptions::new().open(&name).unwrap();
            assert!(super::same_user(client.as_raw_handle()));
        }
    }
}

#[cfg(unix)]
pub async fn ask(hello: &Hello) -> Result<Option<Scope>, String> {
    let s = tokio::net::UnixStream::connect(privacy::gate::socket_path())
        .await
        .map_err(|_| NO_APP.to_string())?;
    // The app keeps the socket in a 0700 dir, but HEAPAI_DATA_DIR may point somewhere shared.
    if !same_user(&s) {
        return Err(NOT_OURS.to_string());
    }
    exchange(s, hello).await
}

/// True only when the socket's server runs as this process's user.
#[cfg(unix)]
fn same_user(s: &tokio::net::UnixStream) -> bool {
    // The peer of a fresh socket pair is this process: our own uid without libc.
    let me = tokio::net::UnixStream::pair().and_then(|(a, _)| a.peer_cred());
    matches!((s.peer_cred(), me), (Ok(p), Ok(m)) if p.uid() == m.uid())
}

#[cfg(not(any(windows, unix)))]
pub async fn ask(_: &Hello) -> Result<Option<Scope>, String> {
    Err(NO_APP.to_string())
}

/// One hello line out, one decision line back. The app gives the user 120 s, so wait a little longer.
#[cfg_attr(not(any(windows, unix)), allow(dead_code))] // tests still use it
pub async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    s: S,
    hello: &Hello,
) -> Result<Option<Scope>, String> {
    let mut s = BufReader::new(s);
    let mut line = serde_json::to_string(hello).map_err(|e| e.to_string())?;
    line.push('\n');
    s.get_mut()
        .write_all(line.as_bytes())
        .await
        .map_err(|_| NO_APP.to_string())?;
    let mut buf = String::new();
    let mut capped = (&mut s).take(MAX_LINE as u64);
    tokio::time::timeout(Duration::from_secs(150), capped.read_line(&mut buf))
        .await
        .map_err(|_| "The app did not answer the approval request.".to_string())?
        .map_err(|_| NO_APP.to_string())?;
    serde_json::from_str::<Decision>(buf.trim())
        .map(|d| d.scope)
        .map_err(|_| "The app sent an unreadable approval answer.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    fn hello() -> Hello {
        Hello {
            session: "s1".into(),
            client: "claude-code".into(),
            client_version: "1".into(),
            pid: 7,
        }
    }

    async fn app_says(reply: &'static [u8]) -> (Result<Option<Scope>, String>, String) {
        let (a, b) = duplex(8192);
        let app = tokio::spawn(async move {
            let mut b = BufReader::new(b);
            let mut got = String::new();
            b.read_line(&mut got).await.unwrap();
            b.get_mut().write_all(reply).await.unwrap();
            got
        });
        let r = exchange(a, &hello()).await;
        (r, app.await.unwrap())
    }

    #[tokio::test]
    async fn sends_hello_and_reads_the_decision() {
        let (r, sent) = app_says(b"{\"scope\":\"redacted\"}\n").await;
        assert_eq!(r, Ok(Some(Scope::Redacted)));
        assert!(sent.contains("\"client\":\"claude-code\"") && sent.ends_with('\n'));
        assert_eq!(app_says(b"{\"scope\":null}\n").await.0, Ok(None));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_socket_served_by_this_account_passes() {
        let p = std::env::temp_dir().join(format!("hai-own-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let _server = tokio::net::UnixListener::bind(&p).unwrap();
        let client = tokio::net::UnixStream::connect(&p).await.unwrap();
        assert!(same_user(&client));
        let _ = std::fs::remove_file(&p);
    }

    #[tokio::test]
    async fn garbage_or_hangup_is_not_a_decision() {
        assert!(app_says(b"yes please\n").await.0.is_err());
        assert!(app_says(b"").await.0.is_err());
    }
}
