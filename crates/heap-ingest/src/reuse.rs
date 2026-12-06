//! `<root>/workspaces/index.json`: (canonical path, size, mtime) → sha, so a reopen skips hashing or
//! extraction. It is only a cache: an unreadable or stale index means "no hit", never an error.
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, PartialEq)]
struct Entry {
    size: u64,
    mtime_ns: u64,
    sha: String,
}

type Index = BTreeMap<String, Entry>;

fn index_path(root: &Path) -> PathBuf {
    root.join("workspaces").join("index.json")
}

fn read_index(root: &Path) -> Index {
    std::fs::read(index_path(root))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Key and stamp of the file as it is now; `None` if it can't be stat'ed.
fn stamp(path: &Path) -> Option<(String, u64, u64)> {
    // Some network and virtual filesystems can't canonicalize; an absolute path still keys the cache.
    let canon = std::fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .ok()?;
    let m = std::fs::metadata(&canon).ok()?;
    let mtime = m
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos() as u64;
    Some((canon.to_string_lossy().into_owned(), m.len(), mtime))
}

pub fn lookup(root: &Path, path: &Path) -> Option<String> {
    let (key, size, mtime_ns) = stamp(path)?;
    let e = read_index(root).remove(&key)?;
    // The index is a file on disk: a hand-edited sha must not become a path.
    (e.size == size && e.mtime_ns == mtime_ns && privacy::workspace::valid_key(&e.sha))
        .then_some(e.sha)
}

pub fn remember(root: &Path, path: &Path, sha: &str) -> std::io::Result<()> {
    let Some((key, size, mtime_ns)) = stamp(path) else {
        return Ok(());
    };
    let mut ix = read_index(root);
    ix.insert(
        key,
        Entry {
            size,
            mtime_ns,
            sha: sha.to_owned(),
        },
    );
    write_atomic(&index_path(root), &serde_json::to_vec(&ix)?)
}

/// A reader never sees a half-written file; concurrent writers each use their own tmp name.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static N: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        // Durable before it becomes visible, so a crash can't leave an empty file under the real name.
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Free space on the disk whose mount point is the longest prefix of `at`; `None` if unknown.
pub fn free_disk(at: &Path) -> Option<u64> {
    // `absolute`, not `canonicalize`: Windows canonical paths are `\\?\C:\…`, which never prefix-match `C:\`.
    let at = std::path::absolute(at).ok()?;
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|d| at.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}
