//! The analysis cache kept next to a heap dump: `<dump name>.heapai/` holding `stamp.json` (which dump and
//! settings it describes) and `summary.json.gz` (what the screens show). Everything read back is untrusted:
//! sizes are capped and any mismatch or parse error is a miss, never an error.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::reuse::write_atomic;

/// Bump when the summary's shape changes; an older cache is then a miss.
pub const FORMAT_VERSION: u32 = 1;

const EDGE: u64 = 1 << 20;
const MAX_SUMMARY: u64 = 256 << 20;
const MAX_STAMP: u64 = 1 << 20;
const STAMP: &str = "stamp.json";
const SUMMARY: &str = "summary.json.gz";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Stamp {
    pub version: u32,
    pub size: u64,
    pub mtime_ns: u128,
    pub head_sha: String,
    pub tail_sha: String,
    /// The whole file's SHA-256 once the background hash has it; not needed to match.
    pub full_sha: Option<String>,
    /// The settings that change results (size model, app packages, masking).
    pub settings: serde_json::Value,
}

fn sha_of(f: &mut File, from: u64, len: u64) -> io::Result<String> {
    f.seek(SeekFrom::Start(from))?;
    let mut buf = Vec::with_capacity(len as usize);
    f.take(len).read_to_end(&mut buf)?;
    Ok(Sha256::digest(&buf)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Who the dump is: size, modified time, and hashes of its first and last MiB (mtime alone is not trusted).
pub fn stamp_of(dump: &Path, settings: serde_json::Value) -> io::Result<Stamp> {
    let mut f = File::open(dump)?;
    let meta = f.metadata()?;
    let size = meta.len();
    let mtime_ns = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let edge = size.min(EDGE);
    Ok(Stamp {
        version: FORMAT_VERSION,
        size,
        mtime_ns,
        head_sha: sha_of(&mut f, 0, edge)?,
        tail_sha: sha_of(&mut f, size - edge, edge)?,
        full_sha: None,
        settings,
    })
}

fn next_to(dump: &Path) -> PathBuf {
    let mut name = dump.file_name().unwrap_or_default().to_os_string();
    name.push(".heapai");
    dump.with_file_name(name)
}

/// The fallback folder's name: cheap to compute before an open (unlike the full-file workspace key) and the
/// same for any copy of the same bytes.
pub fn fallback_key(stamp: &Stamp) -> String {
    let id = format!("{}:{}:{}", stamp.size, stamp.head_sha, stamp.tail_sha);
    Sha256::digest(id.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The cache folder: next to the dump when that folder can be written, else `<workspace>/heapai`.
pub fn dir_for(dump: &Path, workspace_dir: &Path) -> PathBuf {
    let dir = next_to(dump);
    let probe = dir.join(".probe");
    let existed = dir.is_dir();
    let ok = std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    if !existed {
        // write() makes it again; a miss that is never saved leaves nothing behind.
        let _ = std::fs::remove_dir(&dir);
    }
    if ok {
        dir
    } else {
        workspace_dir.join("heapai")
    }
}

/// The cached summary when `dir` holds one for exactly this dump and these settings.
pub fn read(dir: &Path, want: &Stamp) -> Option<serde_json::Value> {
    let mut raw = Vec::new();
    File::open(dir.join(STAMP))
        .ok()?
        .take(MAX_STAMP)
        .read_to_end(&mut raw)
        .ok()?;
    let mut got: Stamp = serde_json::from_slice(&raw).ok()?;
    let mut want = want.clone();
    (got.full_sha, want.full_sha) = (None, None);
    if got != want {
        return None;
    }
    let mut json = Vec::new();
    GzDecoder::new(File::open(dir.join(SUMMARY)).ok()?)
        .take(MAX_SUMMARY + 1)
        .read_to_end(&mut json)
        .ok()?;
    if json.len() as u64 > MAX_SUMMARY {
        return None;
    }
    serde_json::from_slice(&json).ok()
}

/// Save a summary; the stamp goes last, so a crash part-way leaves a miss, never a wrong hit.
pub fn write(dir: &Path, stamp: &Stamp, summary: &serde_json::Value) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    match std::fs::remove_file(dir.join(STAMP)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    gz.write_all(&serde_json::to_vec(summary)?)?;
    write_atomic(&dir.join(SUMMARY), &gz.finish()?)?;
    write_atomic(&dir.join(STAMP), &serde_json::to_vec(stamp)?)
}

/// Forget the cache in both places it can live; a folder that is not there is fine.
pub fn remove(dump: &Path, workspace_dir: &Path) -> io::Result<()> {
    for dir in [next_to(dump), workspace_dir.join("heapai")] {
        // A file under that name is not ours (dir_for fell back to the workspace for it): leave it.
        if !dir.is_dir() {
            continue;
        }
        match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}
