//! AI connections, keychain, cost maths and per-analysis AI state.
pub mod analysis;
pub mod assess;
pub mod claims;
pub mod cli;
pub mod compact;
pub mod conn;
pub mod cost;
pub mod http;
pub mod pack;
pub mod playbook;
pub mod probe;
pub mod secret;
pub mod store;
pub mod talk;
pub mod types;
pub mod wire;

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("Could not read or write AI settings: {0}")]
    Io(#[from] std::io::Error),
    #[error("AI settings are unreadable ({0}). Fix or delete the file to start over.")]
    Config(String),
    #[error("The system keychain refused the request: {0}")]
    Keychain(String),
    #[error("Offline mode is on — turn it off to use {0}, or use a local model.")]
    Offline(String),
    #[error("The provider answered {status}: {message}")]
    Http { status: u16, message: String },
    #[error("The provider declined to answer this request.")]
    Refused,
    #[error("Could not reach the provider: {0}")]
    Network(String),
    #[error("The agent CLI took too long and was stopped.")]
    TimedOut,
    #[error("Cancelled.")]
    Cancelled,
    #[error("The provider's answer was not usable: {0}")]
    BadAnswer(String),
    /// Carries the usage so a truncated (but billed) answer still counts against the budget.
    #[error("The provider's answer was not usable: The answer was cut off (max tokens).")]
    CutOff { tokens_in: u64, tokens_out: u64 },
    #[error("The audit log could not be written, so nothing was sent: {0}")]
    Audit(String),
}

/// Send one request over the connection's path: HTTP for API kinds, the agent CLI otherwise.
pub fn ask(
    conn: &conn::Connection,
    key: Option<&str>,
    exe: Option<&std::path::Path>,
    model: &str,
    req: &wire::Req,
    cancel: &std::sync::atomic::AtomicBool,
    on_progress: &dyn Fn(u64),
) -> Result<wire::Answer, AiError> {
    use conn::Kind;
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(AiError::Cancelled);
    }
    match conn.kind {
        Kind::Anthropic | Kind::OpenAi => http::send(conn, key, model, req, cancel, on_progress),
        Kind::ClaudeCode | Kind::Codex => {
            let exe =
                exe.ok_or_else(|| AiError::Config("no agent CLI path for this connection".into()))?;
            // The CLI talks to its own cloud: offline mode blocks it like any remote destination.
            if !privacy::net_allowed() {
                return Err(AiError::Offline(conn.destination()));
            }
            let fallback = serde_json::json!({"type":"object"});
            cli::run(
                conn.kind,
                exe,
                &format!("{}\n\n{}", req.system, req.user),
                req.schema.as_ref().unwrap_or(&fallback),
                cancel,
                std::time::Duration::from_secs(180),
            )
        }
    }
}
