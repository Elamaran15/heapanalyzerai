//! App-wide source list (`<root>/sources.json`) and the materialised source dirs (`<root>/sources/<id>/`).
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::git::{self, Rev};
use crate::precheck::{Input, sniff};
use crate::reuse::write_atomic;
use crate::{ErrorKind, IngestError, Limits, SourceStats, extract_source};

/// Written last into a materialised dir; holds the skipped count so a reuse reports it too.
const MARKER: &str = ".complete";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceSpec {
    Folder { path: String },
    Git { url: String, rev: Rev },
    Archive { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub spec: SourceSpec,
    pub dir: PathBuf,
    pub label: String,
    pub skipped: u64,
}

fn id_of(spec: &SourceSpec) -> String {
    let json = serde_json::to_string(spec).unwrap_or_default();
    let hex: String = Sha256::digest(json.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    hex[..16].to_owned()
}

fn sources_dir(root: &Path) -> PathBuf {
    root.join("sources")
}

/// `host/path@rev` without userinfo, query or fragment, so a token pasted into the URL can't reach a label.
fn git_label(url: &str, rev: &Rev) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next().unwrap_or("");
    let path = path.trim_end_matches('/').trim_end_matches(".git");
    let (Rev::Branch(r) | Rev::Tag(r) | Rev::Commit(r)) = rev;
    format!("{host}/{path}@{r}")
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Removes its dir on drop unless kept, so an error or cancel never leaves a half-extracted source.
struct Partial(Option<PathBuf>);
impl Partial {
    fn keep(mut self) {
        self.0 = None;
    }
}
impl Drop for Partial {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_dir_all(p);
        }
    }
}

/// Fills `<root>/sources/<id>/` through a temp dir, or reuses it if its marker says it is complete.
fn materialise(
    root: &Path,
    id: &str,
    fill: impl FnOnce(&Path) -> Result<SourceStats, IngestError>,
) -> Result<(PathBuf, u64), IngestError> {
    let dir = sources_dir(root).join(id);
    if let Some(n) = std::fs::read_to_string(dir.join(MARKER))
        .ok()
        .and_then(|s| s.trim().parse().ok())
    {
        return Ok((dir, n));
    }
    static N: AtomicU64 = AtomicU64::new(0);
    let tmp = sources_dir(root).join(format!(
        ".partial-src-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&tmp)?;
    let guard = Partial(Some(tmp.clone()));
    let stats = fill(&tmp)?;
    std::fs::write(tmp.join(MARKER), stats.skipped.to_string())?;
    // A dir without a marker is left over from a crash; replace it.
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::rename(&tmp, &dir)?;
    guard.keep();
    Ok((dir, stats.skipped))
}

pub fn add(
    root: &Path,
    spec: SourceSpec,
    token: Option<&str>,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<Source, IngestError> {
    let id = id_of(&spec);
    let (dir, label, skipped) = match &spec {
        SourceSpec::Folder { path } => {
            let dir = std::fs::canonicalize(path)?;
            if !dir.is_dir() {
                return Err(IngestError::new(
                    ErrorKind::Unsupported,
                    "Not a folder",
                    format!("{path} is not a folder."),
                ));
            }
            (dir, path.clone(), 0)
        }
        SourceSpec::Git { url, rev } => {
            let (dir, skipped) = materialise(root, &id, |out| {
                git::fetch(url, rev, token, out, cancel, progress)
            })?;
            (dir, git_label(url, rev), skipped)
        }
        SourceSpec::Archive { path } => {
            let Input::Archive(kind) = sniff(Path::new(path))? else {
                return Err(IngestError::new(
                    ErrorKind::Unsupported,
                    "Not a source archive",
                    "Choose a .zip, .tar.gz or .gz file.",
                ));
            };
            // Dump limits (1000 entries) are far too small for a source tree.
            let limits = Limits {
                max_entries: 200_000,
                max_bytes: 2 << 30,
                ..Limits::default()
            };
            let (dir, skipped) = materialise(root, &id, |out| {
                extract_source(Path::new(path), kind, out, &limits, cancel)
            })?;
            (dir, file_name(path), skipped)
        }
    };
    Ok(Source {
        id,
        spec,
        dir,
        label,
        skipped,
    })
}

/// A missing or corrupt file is an empty list, never an error.
pub fn load(root: &Path) -> Vec<Source> {
    std::fs::read(root.join("sources.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(root: &Path, sources: &[Source]) -> std::io::Result<()> {
    write_atomic(&root.join("sources.json"), &serde_json::to_vec(sources)?)
}

/// Deletes the materialised dir of a git or archive source. A folder is the user's own and is never touched;
/// anything that doesn't resolve to a dir strictly inside `<root>/sources/` (e.g. a hand-edited list) is refused.
pub fn remove_dir(root: &Path, source: &Source) -> std::io::Result<()> {
    if matches!(source.spec, SourceSpec::Folder { .. }) {
        return Ok(());
    }
    let (Ok(base), Ok(dir)) = (
        std::fs::canonicalize(sources_dir(root)),
        std::fs::canonicalize(&source.dir),
    ) else {
        return Ok(());
    };
    if dir == base || !dir.starts_with(&base) {
        return Ok(());
    }
    std::fs::remove_dir_all(dir)
}
