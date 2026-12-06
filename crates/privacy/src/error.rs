#[derive(Debug, thiserror::Error)]
pub enum PrivacyError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
    #[error("settings.json is unreadable: {0}")]
    Settings(String),
    #[error("not a workspace key: {0}")]
    BadKey(String),
}
