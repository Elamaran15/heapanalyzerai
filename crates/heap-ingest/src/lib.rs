mod archive;
mod error;
pub mod git;
mod open;
pub mod precheck;
pub mod reuse;
pub mod sidecar;
pub mod sources;

pub use archive::source_archive::{SourceStats, extract_source};
pub use archive::{ArchiveKind, Extracted, Limits, extract};
pub use error::{ErrorKind, IngestError};
pub use open::{IngestOptions, IngestStage, Opened, finish_hash, open};
