//! `open`: sniff → reuse lookup → extract or hash → RAM check → index → dump card (spec §4).
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::SystemTime;

use heap_core::{HeapDump, OpenOptions, Stage};
use privacy::workspace::Workspace;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::archive::{Limits, extract};
use crate::error::{ErrorKind, IngestError};
use crate::precheck::{
    DumpCard, Input, RamInfo, RamVerdict, main_class, pid_from_name, ram_check, sniff,
};
use crate::reuse::{lookup, remember, write_atomic};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IngestStage {
    Checking,
    Extracting,
    Hashing,
    Reading,
    Indexing,
    Threads,
    Sizes,
}

pub struct IngestOptions<'a> {
    pub root: &'a Path,
    pub ram: RamInfo,
    pub limits: Limits,
    pub free_disk: Option<u64>,
    pub progress: &'a (dyn Fn(IngestStage, u64, u64) + Sync),
    /// An `Arc` because the hashing thread outlives `open` and must still see a later cancel.
    pub cancel: &'a Arc<AtomicBool>,
}

pub struct Opened {
    pub dump: HeapDump,
    pub card: DumpCard,
    pub workspace: Option<Workspace>,
    /// Plain `.hprof` not seen before: join it, then call `finish_hash`.
    pub hashing: Option<JoinHandle<Option<String>>>,
}

fn workspace(root: &Path, sha: &str) -> Result<Workspace, IngestError> {
    Workspace::open(root, sha).map_err(|e| {
        IngestError::new(
            ErrorKind::Io,
            "Could not create the analysis workspace",
            format!(
                "{e}. Make sure {} is writable, or set HEAPAI_DATA_DIR to a writable folder.",
                root.display()
            ),
        )
    })
}

fn write_meta(ws: &Workspace, card: &DumpCard) -> Result<(), IngestError> {
    let json = serde_json::to_vec_pretty(card).map_err(std::io::Error::from)?;
    Ok(write_atomic(&ws.dir.join("meta.json"), &json)?)
}

/// Removes the extraction dir on every exit; after a successful rename it is just empty.
struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn partial_dir(root: &Path) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let mut h = Sha256::new();
    h.update(format!(
        "{:?}{}{}",
        SystemTime::now(),
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let tag: String = h.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    root.join("workspaces").join(format!(".partial-{tag}"))
}

/// Extracts into a fresh partial dir and moves the result into `<root>/workspaces/<sha>/`.
fn extract_into_workspace(
    path: &Path,
    kind: crate::ArchiveKind,
    opts: &IngestOptions,
) -> Result<(Workspace, PathBuf), IngestError> {
    let partial = Partial(partial_dir(opts.root));
    let progress = |done, total| (opts.progress)(IngestStage::Extracting, done, total);
    let x = extract(
        path,
        kind,
        &partial.0,
        &opts.limits,
        opts.free_disk,
        &progress,
        opts.cancel,
    )?;
    let ws = workspace(opts.root, &x.sha256)?;
    let target = ws.dir.join("dump.hprof");
    // Same sha means same bytes: an existing full-length copy wins and the partial goes with its dir.
    // A shorter one (an earlier crash) is replaced.
    if std::fs::metadata(&target).map(|m| m.len()).ok() != Some(x.bytes) {
        std::fs::OpenOptions::new()
            .write(true)
            .open(&x.path)?
            .sync_all()?;
        if let Err(e) = std::fs::rename(&x.path, &target)
            && std::fs::metadata(&target).map(|m| m.len()).ok() != Some(x.bytes)
        {
            return Err(e.into());
        }
    }
    // Only a cache: failing to record it costs a re-extract next time, not this open.
    let _ = remember(opts.root, path, &x.sha256);
    Ok((ws, target))
}

/// `<ws>/dump.hprof` if its length matches the card in `meta.json`; anything else means re-extract.
fn intact_dump(ws_dir: &Path) -> Option<PathBuf> {
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(ws_dir.join("meta.json")).ok()?).ok()?;
    let dump = ws_dir.join("dump.hprof");
    (Some(std::fs::metadata(&dump).ok()?.len()) == meta["file_size"].as_u64()).then_some(dump)
}

/// Streams the file through SHA-256; `None` on cancel or a read error.
fn spawn_hash(
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    abandon: Arc<AtomicBool>,
) -> JoinHandle<Option<String>> {
    std::thread::spawn(move || {
        let mut f = std::fs::File::open(path).ok()?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            if cancel.load(Ordering::Relaxed) || abandon.load(Ordering::Relaxed) {
                return None;
            }
            let n = f.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
    })
}

/// Stops the hashing thread if `open` fails after spawning it.
struct Abandon(Option<Arc<AtomicBool>>);
impl Drop for Abandon {
    fn drop(&mut self) {
        if let Some(f) = &self.0 {
            f.store(true, Ordering::Relaxed);
        }
    }
}

pub fn open(path: &Path, opts: &IngestOptions) -> Result<Opened, IngestError> {
    let report = opts.progress;
    report(IngestStage::Checking, 0, 1);
    let input = sniff(path)?;
    report(IngestStage::Checking, 1, 1);
    let hit = lookup(opts.root, path);
    let compressed = std::fs::metadata(path)?.len();

    let mut hashing = None;
    let mut abandon = Abandon(None);
    let (dump_path, ws, compressed_size) = match input {
        Input::Archive(kind) => {
            let reuse = hit
                .as_deref()
                .and_then(|sha| intact_dump(&opts.root.join("workspaces").join(sha)));
            let (ws, p) = match (reuse, hit) {
                (Some(p), Some(sha)) => (workspace(opts.root, &sha)?, p),
                _ => extract_into_workspace(path, kind, opts)?,
            };
            (p, Some(ws), Some(compressed))
        }
        Input::Hprof => {
            let ws = match hit {
                Some(sha) => Some(workspace(opts.root, &sha)?),
                None => {
                    let stop = Arc::new(AtomicBool::new(false));
                    hashing = Some(spawn_hash(
                        path.to_path_buf(),
                        opts.cancel.clone(),
                        stop.clone(),
                    ));
                    abandon.0 = Some(stop);
                    None
                }
            };
            (path.to_path_buf(), ws, None)
        }
    };
    let ram = ram_check(heap_core::estimate(&dump_path)?, opts.ram)?;

    // heap-core sizes before threads; the UI lists Threads first and sizing takes milliseconds,
    // so its stage is reported once threads are done.
    let forward = |s: Stage, done, total| {
        let s = match s {
            Stage::Reading => IngestStage::Reading,
            Stage::Indexing => IngestStage::Indexing,
            Stage::Threads => IngestStage::Threads,
            Stage::Sizes => return,
        };
        report(s, done, total);
    };
    let dump = HeapDump::open_with(
        &dump_path,
        &OpenOptions {
            progress: Some(&forward),
            cancel: Some(opts.cancel.as_ref()),
        },
    )?;
    report(IngestStage::Threads, 0, 1);
    dump.threads();
    report(IngestStage::Threads, 1, 1);
    report(IngestStage::Sizes, 1, 1);

    let card = build_card(path, &dump, compressed_size, ws.as_ref(), ram);
    if let Some(ws) = &ws {
        write_meta(ws, &card)?;
    }
    abandon.0 = None;
    Ok(Opened {
        dump,
        card,
        workspace: ws,
        hashing,
    })
}

fn build_card(
    input: &Path,
    dump: &HeapDump,
    compressed_size: Option<u64>,
    ws: Option<&Workspace>,
    ram: RamVerdict,
) -> DumpCard {
    let file_name = input
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let props = dump.system_properties(&["java.version", "sun.java.command"]);
    let prop = |k: &str| {
        props
            .iter()
            .find(|(pk, _)| pk == k)
            .map(|(_, v)| v.as_str())
    };
    // Heap text is untrusted: only what survives redaction reaches the card.
    let clean = |s: &str| privacy::redact(s, &privacy::Ctx::default()).text;
    let summary = dump.summary();
    let mut warnings = Vec::new();
    // `truncated` also covers damaged records; "ends early" is only for a file cut short.
    if summary.truncated && dump.index.damaged_at.is_empty() {
        warnings.push("ends early — results are partial".to_owned());
    }
    warnings.extend(summary.warnings);
    if let RamVerdict::Tight { available, .. } = ram {
        warnings.push(format!(
            "Only {:.1} GB of RAM is free right now; close other apps for best results.",
            available as f64 / GIB
        ));
    }
    DumpCard {
        pid: pid_from_name(&file_name),
        file_name,
        file_size: summary.file_bytes,
        compressed_size,
        format: dump.header.format.clone(),
        id_size: dump.header.id_size,
        captured_at_ms: dump.header.timestamp_ms,
        sha256: ws.map(|w| w.key.clone()),
        jvm_version: prop("java.version").map(clean),
        main_class: prop("sun.java.command")
            .and_then(main_class)
            .map(|m| clean(&m)),
        ram,
        warnings,
    }
}

/// Called once the hashing thread returns: records the sha and writes the card to its workspace.
pub fn finish_hash(
    root: &Path,
    path: &Path,
    sha: &str,
    card: &mut DumpCard,
) -> Result<(), IngestError> {
    card.sha256 = Some(sha.to_owned());
    let ws = workspace(root, sha)?;
    write_meta(&ws, card)?;
    // Only a cache, as in `extract_into_workspace`.
    let _ = remember(root, path, sha);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abandon_stops_the_hashing_thread() {
        let stop = Arc::new(AtomicBool::new(false));
        drop(Abandon(Some(stop.clone())));
        assert!(stop.load(Ordering::Relaxed));
        // The thread checks the flag before its first read, so it returns without a sha.
        let me = std::env::current_exe().unwrap();
        let h = spawn_hash(me, Arc::new(AtomicBool::new(false)), stop);
        assert_eq!(h.join().unwrap(), None);
    }
}
