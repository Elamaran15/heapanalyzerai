//! Locked-down Claude Code / Codex CLI adapter: no tools, no MCP, no network of ours, prompt on stdin only.
use crate::AiError;
use crate::conn::{Kind, Tier};
use crate::wire::{Answer, first_json_object};
use serde_json::{Value, json};
use std::collections::hash_map::RandomState;
use std::ffi::{OsStr, OsString};
use std::hash::BuildHasher;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Flags that must never reach a spawned CLI.
pub const BANNED: &[&str] = &[
    "bypassPermissions",
    "danger-full-access",
    "--dangerously",
    "--yolo",
    "workspace-write",
];
const CAP_BYTES: usize = 4 * 1024 * 1024;
const OLD_CLI: &str =
    "Update Claude Code / Codex CLI: this version does not support the locked-down flags.";
const BATCH_SHIM: &str =
    "This CLI install can't be run safely (batch shim); install the native binary or update it.";

fn candidates(kind: Kind) -> Vec<&'static str> {
    let (exe, cmd, _bare) = match kind {
        Kind::ClaudeCode => ("claude.exe", "claude.cmd", "claude"),
        Kind::Codex => ("codex.exe", "codex.cmd", "codex"),
        _ => return vec![],
    };
    #[cfg_attr(windows, allow(unused_mut))]
    let mut v = vec![exe, cmd];
    #[cfg(not(windows))]
    v.push(_bare);
    v
}

/// First match per CLI on `PATH`, preferring `.exe` (batch files get re-escaped by Windows).
pub fn detect() -> Vec<(Kind, PathBuf)> {
    detect_in(&search_path())
}

/// `PATH` for finding and running the CLIs. A macOS app opened from Finder gets launchd's bare
/// `/usr/bin:/bin:/usr/sbin:/sbin`, which misses where the installers and Homebrew put the CLIs (and node).
fn search_path() -> OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    if cfg!(target_os = "macos") {
        with_mac_dirs(&path, std::env::var_os("HOME"))
    } else if cfg!(windows) {
        with_windows_dirs(&path, std::env::var_os("USERPROFILE"))
    } else {
        path
    }
}

/// Claude Code's native installer puts `claude.exe` in `%USERPROFILE%\.localin` without adding it to `PATH`.
fn with_windows_dirs(path: &OsStr, home: Option<OsString>) -> OsString {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|d| d.has_root())
        .collect();
    if let Some(h) = home.map(PathBuf::from).filter(|h| h.has_root()) {
        dirs.push(h.join(".local").join("bin"));
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| path.to_owned())
}

fn with_mac_dirs(path: &OsStr, home: Option<OsString>) -> OsString {
    // Relative entries (an empty PATH or HOME gives "") would resolve against the cwd.
    let mut dirs: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|d| d.has_root())
        .collect();
    if let Some(h) = home.map(PathBuf::from).filter(|h| h.has_root()) {
        dirs.push(h.join(".local/bin")); // Claude Code's native installer
        dirs.push(h.join(".claude/local")); // its older per-user install
    }
    // Homebrew on Apple Silicon, then Intel (also npm's default global prefix).
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    std::env::join_paths(dirs).unwrap_or_else(|_| path.to_owned())
}

/// Relative and empty PATH entries are skipped: they would resolve against the current directory.
fn detect_in(path: &OsStr) -> Vec<(Kind, PathBuf)> {
    let dirs: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .collect();
    [Kind::ClaudeCode, Kind::Codex]
        .into_iter()
        .filter_map(|k| {
            candidates(k)
                .iter()
                .find_map(|c| dirs.iter().map(|d| d.join(c)).find(|p| p.is_file()))
                .map(|p| (k, p))
        })
        .collect()
}

/// Command line without the program. Writes nothing; the prompt is never part of it.
/// `schema` must be one of our own constants: it is passed to the CLI as an argument.
pub fn argv(kind: Kind, scratch: &Path, schema: &Value) -> Vec<String> {
    let s = |p: &str| scratch.join(p).to_string_lossy().into_owned();
    match kind {
        Kind::ClaudeCode => vec![
            "-p".into(),
            "--tools".into(),
            String::new(),
            "--strict-mcp-config".into(),
            "--mcp-config".into(),
            s("mcp.json"),
            "--settings".into(),
            s("settings.json"),
            "--output-format".into(),
            "json".into(),
            "--json-schema".into(),
            schema.to_string(),
            "--max-turns".into(),
            "3".into(),
        ],
        Kind::Codex => vec![
            "exec".into(),
            "--sandbox".into(),
            "read-only".into(),
            "--skip-git-repo-check".into(),
            "-C".into(),
            scratch.to_string_lossy().into_owned(),
            "-c".into(),
            "mcp_servers={}".into(),
            "--output-schema".into(),
            s("schema.json"),
            "-o".into(),
            s("answer.json"),
            "-".into(),
        ],
        _ => vec![],
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Fresh, never-reused temp dir, removed on drop in every path.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self, AiError> {
        let base = std::env::temp_dir();
        let pid = std::process::id();
        let mut name = format!("heapai-ai-{pid}-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        for _ in 0..16 {
            let p = base.join(&name);
            match std::fs::create_dir(&p) {
                Ok(()) => return Ok(Scratch(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let r =
                        RandomState::new().hash_one((pid, NEXT.fetch_add(1, Ordering::Relaxed)));
                    name = format!("heapai-ai-{pid}-{r:x}");
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not create a fresh scratch directory",
        )
        .into())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Reads up to the cap, sends it, then keeps emptying the pipe so the child never blocks.
fn drain(mut r: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut r).take(CAP_BYTES as u64).read_to_end(&mut buf);
        let _ = tx.send(buf);
        let _ = std::io::copy(&mut r, &mut std::io::sink());
    });
    rx
}

fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let _ = Command::new(Path::new(&root).join("System32").join("taskkill.exe"))
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", &format!("-{}", child.id())]) // the child leads its own group
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Run `cmd` with `stdin`, polling every 100 ms; kill the whole tree on cancel or after `cap`.
pub fn spawn_capped(
    mut cmd: Command,
    stdin: &str,
    cancel: &AtomicBool,
    cap: Duration,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), AiError> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidInput {
                AiError::BadAnswer(BATCH_SHIM.into())
            } else {
                AiError::Io(e)
            }
        })?;
    let out = drain(child.stdout.take().expect("piped"));
    let err = drain(child.stderr.take().expect("piped"));
    let mut sin = child.stdin.take().expect("piped");
    let data = stdin.as_bytes().to_vec();
    // Own thread: a child that never reads stdin must not block the poll loop.
    std::thread::spawn(move || {
        let _ = sin.write_all(&data);
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) => {}
            Err(e) => {
                kill_tree(&mut child);
                break Err(AiError::Io(e));
            }
        }
        if cancel.load(Ordering::Relaxed) {
            kill_tree(&mut child);
            break Err(AiError::Cancelled);
        }
        if start.elapsed() >= cap {
            kill_tree(&mut child);
            break Err(AiError::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // A surviving grandchild may hold the pipes open: wait at most 2 s in total for both, then move on.
    let deadline = Instant::now() + Duration::from_secs(2);
    let left = || deadline.saturating_duration_since(Instant::now());
    let o = out.recv_timeout(left()).unwrap_or_default();
    let e = err.recv_timeout(left()).unwrap_or_default();
    Ok((status?, o, e))
}

fn bad(s: &str) -> AiError {
    AiError::BadAnswer(privacy::egress::clean(s, 300))
}

/// The CLI's result object: the whole output, or its last JSON line (some versions print notices before it).
fn result_json(stdout: &[u8]) -> Option<Value> {
    serde_json::from_slice(stdout).ok().or_else(|| {
        String::from_utf8_lossy(stdout).lines().rev().find_map(|l| {
            serde_json::from_str::<Value>(l.trim())
                .ok()
                .filter(Value::is_object)
        })
    })
}

fn parse_claude(stdout: &[u8]) -> Result<Answer, AiError> {
    let v = result_json(stdout).ok_or_else(|| bad("The CLI printed no JSON."))?;
    let result = v["result"].as_str().unwrap_or("");
    if v["is_error"] == true || v.get("subtype").is_some_and(|s| s != "success") {
        return Err(bad(if result.is_empty() {
            "The CLI reported an error."
        } else {
            result
        }));
    }
    let json = v
        .get("structured_output")
        .filter(|s| !s.is_null())
        .cloned()
        .or_else(|| first_json_object(result));
    let n = |k: &str| v["usage"][k].as_u64().unwrap_or(0);
    Ok(Answer {
        text: result.to_string(),
        json,
        tool_called: false,
        tokens_in: n("input_tokens")
            + n("cache_creation_input_tokens")
            + n("cache_read_input_tokens"),
        tokens_out: n("output_tokens"),
    })
}

/// Claude reports login problems inside the JSON, even with a non-zero exit. When there is no
/// JSON, the reason is stderr, else stdout, else the exit code: never an empty message.
fn claude_result(ok: bool, code: Option<i32>, out: &[u8], err: &[u8]) -> Result<Answer, AiError> {
    match parse_claude(out) {
        // A result object says what went wrong (not logged in, ...) even with a failing exit: keep its words.
        Err(_) if !ok && result_json(out).is_none() => {
            let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
            let (e, o) = (text(err), text(out));
            let exit = code.map_or("no exit code".into(), |c| format!("exit code {c}"));
            Err(bad(&match (e.is_empty(), o.is_empty()) {
                (false, _) => e,
                (true, false) => format!("{o} ({exit})"),
                (true, true) => format!("Claude Code stopped with {exit} and printed nothing."),
            }))
        }
        r => r,
    }
}

/// The CLI sees dump text, so it must not inherit unrelated secrets (cloud keys, tokens): only what it needs to
/// start, find its own login, and reach its provider.
fn keep_env(name: &std::ffi::OsStr) -> bool {
    const EXACT: &[&str] = &[
        "PATH",
        "PATHEXT",
        "SYSTEMROOT",
        "SYSTEMDRIVE",
        "WINDIR",
        "COMSPEC",
        "HOME",
        "USERPROFILE",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "TEMP",
        "TMP",
        "TMPDIR",
        "USER",
        "USERNAME",
        "LOGNAME",
        "LANG",
        "LC_ALL",
        "TERM",
        "SHELL",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "ALL_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "NODE_EXTRA_CA_CERTS",
    ];
    const PREFIX: &[&str] = &["ANTHROPIC_", "CLAUDE_", "OPENAI_", "CODEX_"];
    let n = name.to_string_lossy().to_ascii_uppercase();
    EXACT.contains(&n.as_str()) || PREFIX.iter().any(|p| n.starts_with(p))
}

/// One locked-down CLI call. The prompt goes to stdin only.
pub fn run(
    kind: Kind,
    exe: &Path,
    prompt: &str,
    schema: &Value,
    cancel: &AtomicBool,
    cap: Duration,
) -> Result<Answer, AiError> {
    if candidates(kind).is_empty() {
        return Err(bad("Not an agent CLI connection."));
    }
    let scratch = Scratch::new()?;
    std::fs::write(scratch.0.join("mcp.json"), r#"{"mcpServers":{}}"#)?;
    std::fs::write(
        scratch.0.join("settings.json"),
        r#"{"disableAllHooks":true}"#,
    )?;
    std::fs::write(scratch.0.join("schema.json"), schema.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.args(argv(kind, &scratch.0, schema))
        .current_dir(&scratch.0)
        .env_clear()
        .envs(std::env::vars_os().filter(|(k, _)| keep_env(k)))
        .env("PATH", search_path());
    let (status, out, err) = spawn_capped(cmd, prompt, cancel, cap)?;
    let stderr = String::from_utf8_lossy(&err);
    if kind == Kind::ClaudeCode {
        return claude_result(status.success(), status.code(), &out, &err);
    }
    if !status.success() {
        return Err(bad(&stderr));
    }
    let text = std::fs::read_to_string(scratch.0.join("answer.json"))
        .map_err(|_| bad("The CLI wrote no answer."))?;
    Ok(Answer {
        json: first_json_object(&text),
        text,
        tool_called: false,
        tokens_in: 0,
        tokens_out: 0,
    })
}

pub fn probe_cli(kind: Kind, exe: &Path) -> (Option<Tier>, String) {
    let schema = json!({"type":"object","properties":{"ok":{"type":"boolean"}},"required":["ok"],"additionalProperties":false});
    let r = run(
        kind,
        exe,
        r#"Reply with {"ok": true}"#,
        &schema,
        &AtomicBool::new(false),
        Duration::from_secs(30),
    );
    match r {
        Ok(a) if a.json.as_ref().is_some_and(|j| j["ok"] == true) => {
            (Some(Tier::Full), "Compatible".into())
        }
        Ok(_) => (
            None,
            "The CLI answered, but not in the expected format.".into(),
        ),
        Err(e) => (None, fix(kind, &e)),
    }
}

fn fix(kind: Kind, e: &AiError) -> String {
    let m = e.to_string();
    let l = m.to_lowercase();
    if l.contains("login") || l.contains("auth") || l.contains("not logged") {
        if kind == Kind::Codex {
            "Run `codex login` in a terminal.".into()
        } else {
            "Run `claude` once in a terminal to log in.".into()
        }
    } else if l.contains("unknown") || l.contains("unexpected argument") {
        OLD_CLI.into()
    } else {
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cli_gets_only_the_environment_it_needs() {
        for k in [
            "PATH",
            "Path",
            "USERPROFILE",
            "APPDATA",
            "ANTHROPIC_API_KEY",
            "CLAUDE_CONFIG_DIR",
            "OPENAI_API_KEY",
            "CODEX_HOME",
            "HTTPS_PROXY",
        ] {
            assert!(keep_env(k.as_ref()), "{k} should pass");
        }
        for k in [
            "AWS_SECRET_ACCESS_KEY",
            "GITHUB_TOKEN",
            "DATABASE_URL",
            "NPM_TOKEN",
            "AZURE_CLIENT_SECRET",
        ] {
            assert!(!keep_env(k.as_ref()), "{k} should be dropped");
        }
    }

    #[test]
    fn argv_is_locked_down() {
        let sch = json!({"type":"object"});
        let sp = Path::new("/tmp/s");
        let j = |f: &str| sp.join(f).to_string_lossy().into_owned();
        let v = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let c = argv(Kind::ClaudeCode, sp, &sch);
        assert_eq!(
            c,
            v(&[
                "-p",
                "--tools",
                "",
                "--strict-mcp-config",
                "--mcp-config",
                &j("mcp.json"),
                "--settings",
                &j("settings.json"),
                "--output-format",
                "json",
                "--json-schema",
                r#"{"type":"object"}"#,
                "--max-turns",
                "3",
            ])
        );
        let x = argv(Kind::Codex, sp, &sch);
        assert_eq!(
            x,
            v(&[
                "exec",
                "--sandbox",
                "read-only",
                "--skip-git-repo-check",
                "-C",
                &sp.to_string_lossy(),
                "-c",
                "mcp_servers={}",
                "--output-schema",
                &j("schema.json"),
                "-o",
                &j("answer.json"),
                "-",
            ])
        );
        for a in c.iter().chain(&x) {
            assert!(!BANNED.iter().any(|b| a.contains(b)));
        }
    }

    #[test]
    fn claude_output_parsing() {
        let ok = br#"{"subtype":"success","is_error":false,"result":"x","structured_output":{"ok":true},"usage":{"input_tokens":3,"output_tokens":4}}"#;
        let a = parse_claude(ok).unwrap();
        assert_eq!(
            (a.json, a.tokens_in, a.tokens_out),
            (Some(json!({"ok":true})), 3, 4)
        );
        let a = parse_claude(br#"{"subtype":"success","result":"hi {\"ok\":true}"}"#).unwrap();
        assert_eq!(a.json, Some(json!({"ok":true})));
        assert!(parse_claude(br#"{"is_error":true,"result":"Please login"}"#).is_err());
        assert!(parse_claude(b"nope").is_err());
        // Cached input is still input: a big prompt is mostly cache reads and writes.
        let cached = br#"{"subtype":"success","result":"{}","usage":{"input_tokens":5,"cache_creation_input_tokens":1000,"cache_read_input_tokens":20000,"output_tokens":7}}"#;
        assert_eq!(
            parse_claude(cached)
                .map(|a| (a.tokens_in, a.tokens_out))
                .unwrap(),
            (21005, 7)
        );
        // A notice printed before the result line must not hide the answer.
        let noisy = b"Update available: run claude update\r\n{\"subtype\":\"success\",\"result\":\"{\\\"ok\\\":true}\"}\r\n";
        assert_eq!(parse_claude(noisy).unwrap().json, Some(json!({"ok":true})));
        let e = AiError::BadAnswer("Not logged in".into());
        assert_eq!(fix(Kind::Codex, &e), "Run `codex login` in a terminal.");
    }

    #[test]
    fn a_failed_claude_run_always_says_why() {
        let why = |out: &[u8], err: &[u8]| {
            claude_result(false, Some(1), out, err)
                .unwrap_err()
                .to_string()
        };
        // Nothing on either stream: still a reason, never an empty one.
        assert!(why(b"", b"").contains("exit code 1"), "{}", why(b"", b""));
        assert!(why(b"Something broke", b"").contains("Something broke"));
        assert!(why(b"", b"boom on stderr").contains("boom on stderr"));
        // Login problems arrive inside the JSON, even with a failing exit code.
        let login = br#"{"type":"result","is_error":true,"subtype":"success","result":"Not logged in - Please run /login"}"#;
        // The JSON's own message, not the raw JSON and not the empty stderr.
        assert_eq!(
            why(login, b""),
            "The provider's answer was not usable: Not logged in - Please run /login"
        );
    }

    #[test]
    fn scratch_is_removed() {
        let p = {
            let s = Scratch::new().unwrap();
            assert!(s.0.is_dir());
            s.0.clone()
        };
        assert!(!p.exists());
    }

    #[test]
    fn scratch_is_never_reused() {
        let taken = std::env::temp_dir().join(format!(
            "heapai-ai-{}-{}",
            std::process::id(),
            NEXT.load(Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&taken).unwrap();
        std::fs::write(taken.join("old"), "x").unwrap();
        let s = Scratch::new().unwrap();
        assert_ne!(s.0, taken);
        assert!(!s.0.join("old").exists() && taken.join("old").exists());
        let _ = std::fs::remove_dir_all(&taken);
    }

    #[test]
    fn detect_ignores_relative_path_entries() {
        let rel = format!("heapai-detect-test-{}", std::process::id());
        let abs = std::env::current_dir().unwrap().join(&rel);
        std::fs::create_dir_all(&abs).unwrap();
        std::fs::write(abs.join("claude.exe"), "").unwrap();
        let join = |p: &[&Path]| std::env::join_paths(p).unwrap();
        // "" and "." resolve against the cwd, so only the absolute spelling may match.
        let hit = detect_in(&join(&[Path::new(""), Path::new("."), Path::new(&rel)]));
        let found = detect_in(&join(&[&abs]));
        let _ = std::fs::remove_dir_all(&abs);
        assert!(hit.is_empty());
        assert_eq!(found, vec![(Kind::ClaudeCode, abs.join("claude.exe"))]);
    }

    #[test]
    fn mac_path_adds_the_install_dirs_after_the_users_own() {
        let p = with_mac_dirs(
            &std::env::join_paths(["/usr/bin"]).unwrap(),
            Some("/Users/u".into()),
        );
        let got: Vec<PathBuf> = std::env::split_paths(&p).collect();
        let want = [
            "/usr/bin",
            "/Users/u/.local/bin",
            "/Users/u/.claude/local",
            "/opt/homebrew/bin",
            "/usr/local/bin",
        ];
        assert_eq!(got, want.map(PathBuf::from));
        let no_home: Vec<PathBuf> =
            std::env::split_paths(&with_mac_dirs(OsStr::new(""), Some("".into()))).collect();
        assert!(no_home.iter().all(|d| d.has_root()), "{no_home:?}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_path_adds_the_native_install_dir_after_the_users_own() {
        let p = with_windows_dirs(
            &std::env::join_paths([r"C:\Windows"]).unwrap(),
            Some(r"C:\Users\u".into()),
        );
        let got: Vec<PathBuf> = std::env::split_paths(&p).collect();
        assert_eq!(
            got,
            [r"C:\Windows", r"C:\Users\u\.local\bin"].map(PathBuf::from)
        );
        // An empty HOME is relative ("") and must not become a search dir.
        assert_eq!(with_windows_dirs(OsStr::new(""), Some("".into())), "");
    }

    #[cfg(windows)]
    #[test]
    fn hung_child_is_killed() {
        let ping = || {
            let mut c = Command::new("cmd");
            c.args(["/c", "ping", "-n", "30", "127.0.0.1"]);
            c
        };
        let t = Instant::now();
        let r = spawn_capped(ping(), "x", &AtomicBool::new(false), Duration::from_secs(1));
        assert!(matches!(r, Err(AiError::TimedOut)));
        // Far below ping's 30 s, with room for a slow taskkill on a loaded machine.
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
        let r = spawn_capped(ping(), "x", &AtomicBool::new(true), Duration::from_secs(9));
        assert!(matches!(r, Err(AiError::Cancelled)));
    }
}
