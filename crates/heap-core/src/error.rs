use thiserror::Error;

#[derive(Debug, Error)]
pub enum HeapError {
    #[error("cannot read the dump: {0}")]
    Io(#[from] std::io::Error),
    #[error("this isn't an HPROF heap dump: {0}")]
    NotHprof(String),
    #[error("unsupported input: {0}")]
    Unsupported(String),
    #[error("unsupported identifier size {0} (expected 4 or 8)")]
    UnsupportedIdSize(usize),
    #[error("the dump ends early or is damaged near byte {offset}")]
    Truncated { offset: u64 },
    #[error("unknown heap sub-record 0x{tag:02X} at byte {offset}")]
    UnknownSubRecord { tag: u8, offset: u64 },
    #[error("the analysis was cancelled")]
    Cancelled,
    #[error("cannot compute retention: {0}")]
    Retention(String),
}

pub type Result<T> = std::result::Result<T, HeapError>;
