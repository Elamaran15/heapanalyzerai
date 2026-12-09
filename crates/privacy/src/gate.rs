//! MCP session approval: the one-line JSON messages `heapai mcp` and the app swap over a per-user named pipe
//! (Windows) or Unix socket (macOS).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Structure, counts and findings; heap strings only as hashes.
    Summaries,
    /// Heap strings too, redacted and length-capped.
    Redacted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hello {
    pub session: String,
    /// Self-declared by the agent in MCP `initialize`; can be spoofed.
    pub client: String,
    pub client_version: String,
    pub pid: u32,
}

/// `scope: None` is a denial.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    pub scope: Option<Scope>,
}

/// Longest hello line either side accepts.
pub const MAX_LINE: usize = 4096;

/// Per-user so two users on one machine never share a pipe.
pub fn pipe_name() -> String {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(64)
        .collect();
    format!(r"\\.\pipe\heapai-mcp-{user}")
}

/// Unix: per-user because it sits in this user's data dir, inside a 0700 directory the app creates.
#[cfg(unix)]
pub fn socket_path() -> std::path::PathBuf {
    crate::workspace::root().join("ipc").join("mcp.sock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_is_stable() {
        let d = Decision {
            scope: Some(Scope::Summaries),
        };
        assert_eq!(
            serde_json::to_string(&d).unwrap(),
            r#"{"scope":"summaries"}"#
        );
        let deny: Decision = serde_json::from_str(r#"{"scope":null}"#).unwrap();
        assert!(deny.scope.is_none());
        assert!(pipe_name().starts_with(r"\\.\pipe\heapai-mcp-"));
        assert!(!pipe_name()[9..].contains(['\\', '/']));
    }
}
