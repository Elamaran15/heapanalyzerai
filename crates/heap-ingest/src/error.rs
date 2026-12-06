use heap_core::HeapError;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Unsupported,
    NotHprof,
    TooBig,
    Disk,
    Bomb,
    Archive,
    Cancelled,
    Io,
}

/// Sent to the UI as `{kind, title, guidance}`; the text is for people, so it says what to do next.
#[derive(Debug, Clone, thiserror::Error, Serialize)]
#[error("{title}: {guidance}")]
pub struct IngestError {
    pub kind: ErrorKind,
    pub title: String,
    pub guidance: String,
}

impl IngestError {
    pub(crate) fn new(
        kind: ErrorKind,
        title: impl Into<String>,
        guidance: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            title: title.into(),
            guidance: guidance.into(),
        }
    }
}

impl From<std::io::Error> for IngestError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::StorageFull {
            return Self::new(
                ErrorKind::Disk,
                "The disk is full",
                "Free some space and open the file again.",
            );
        }
        // Opening a dump only reads, so a missing file must not read as a write problem.
        if e.kind() == std::io::ErrorKind::NotFound {
            return Self::new(
                ErrorKind::Io,
                "File not found",
                "Check the path and open the file again.",
            );
        }
        Self::new(
            ErrorKind::Io,
            "Could not read or write the file",
            e.to_string(),
        )
    }
}

impl From<HeapError> for IngestError {
    fn from(e: HeapError) -> Self {
        let msg = e.to_string();
        match e {
            HeapError::Io(io) => io.into(),
            HeapError::Cancelled => {
                Self::new(ErrorKind::Cancelled, "Cancelled", "Nothing was kept.")
            }
            HeapError::Unsupported(_) | HeapError::UnsupportedIdSize(_) => {
                Self::new(ErrorKind::Unsupported, "Unsupported input", msg)
            }
            // A damaged dump is as good as not-a-dump for the user.
            HeapError::NotHprof(_)
            | HeapError::Truncated { .. }
            | HeapError::UnknownSubRecord { .. } => Self::new(
                ErrorKind::NotHprof,
                "This is not a readable HPROF heap dump",
                msg,
            ),
            // Retention is computed after open; reaching here means the engine failed, not the file.
            HeapError::Retention(_) => Self::new(ErrorKind::Io, "Analysis failed", msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::IngestError;

    #[test]
    fn a_missing_file_says_not_found() {
        let e: IngestError = std::io::Error::from(std::io::ErrorKind::NotFound).into();
        assert_eq!(e.title, "File not found");
    }
}
