//! Heap-Analyzer AI desktop shell.
//!
//! The web UI talks to the engine through Tauri IPC commands only — the app opens
//! no network port (doc 03 v2 §3.1, PRD FR-SEC-10). Heavy work runs on blocking
//! threads so the window stays responsive.

mod ai;
mod cache;
mod frame_detail;
mod mcp_gate;
mod source_set;
mod sources;

// Release builds must come from `pnpm tauri build`; a plain `cargo build --release`
// would load the UI from the dev server (localhost:1420) and show an error page.
#[cfg(all(dev, not(debug_assertions)))]
compile_error!(
    "build the desktop app with `pnpm tauri build` (plain cargo release builds don't embed the UI)"
);

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use heap_core::inspect::{FieldPage, HistogramQuery, ObjectSummary};
use heap_core::search::{SearchHit, SearchQuery, rank};
use heap_core::threads::ThreadStack;
use heap_core::{HeapDump, HistogramRow, RetainedSize, RetentionPaths};
use heap_ingest::git;
use heap_ingest::precheck::{DumpCard, RamInfo};
use heap_ingest::sources::{self as ingest_sources, Source, SourceSpec};
use heap_ingest::{ErrorKind, IngestError, IngestOptions, IngestStage, Limits};
use privacy::audit::{AuditEvent, AuditKind, Channel, audit, audit_global};
use privacy::purge::{auto_purge, secure_delete, sweep_scratch};
use privacy::settings::{self, Settings};
use privacy::workspace::{self, Workspace};
use report::{Format, Preset};
use serde::{Deserialize, Serialize};
use source_set::{SourceSet, host_of};
use sources::{LineAnnotation, SourceFile, SourceIndex, SourceTreeNode};
use tauri::Manager;

#[derive(Default)]
struct AppState {
    dump: Mutex<Option<Arc<HeapDump>>>,
    sources: Mutex<Option<Arc<SourceSet>>>,
    dump_path: Arc<Mutex<Option<PathBuf>>>,
    ws: Arc<Mutex<Option<Workspace>>>,
    /// Cancel flag of the newest open; an older job sees it replaced and discards its result.
    job: Mutex<Option<Arc<AtomicBool>>>,
    /// Cancel flag of the running source add; separate so opening a dump never kills a clone.
    clone_job: Mutex<Option<Arc<AtomicBool>>>,
    card: Mutex<Option<DumpCard>>,
    /// After a reopen from the saved summary: what the screens show until the full heap is in.
    summary: Mutex<Option<Arc<cache::Summary>>>,
    /// Yields the full heap once the background open installs it; closed if that job is replaced or fails.
    live: Mutex<Option<tokio::sync::watch::Receiver<Option<Arc<HeapDump>>>>>,
    /// Held while the cache is written or removed, so a late write can never land after "Delete analysis".
    cache_lock: Mutex<()>,
    /// True while saved sources load at startup; a reopen waits for them, since they are part of the cache key.
    restoring: (Mutex<bool>, std::sync::Condvar),
}

impl AppState {
    /// Installs a new job and cancels the previous one under one lock.
    fn begin_job(&self) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        if let Some(old) = self.job.lock().unwrap().replace(flag.clone()) {
            old.store(true, Ordering::Relaxed);
        }
        flag
    }

    fn begin_restore(&self) {
        *self.restoring.0.lock().unwrap() = true;
    }

    fn end_restore(&self) {
        *self.restoring.0.lock().unwrap() = false;
        self.restoring.1.notify_all();
    }

    /// Blocks until the startup sources restore is done; gives up after a minute rather than never opening.
    fn wait_restored(&self) {
        let busy = self.restoring.0.lock().unwrap();
        let _ =
            self.restoring
                .1
                .wait_timeout_while(busy, std::time::Duration::from_secs(60), |b| *b);
    }

    fn is_current(&self, job: &Arc<AtomicBool>) -> bool {
        (self.job.lock().unwrap().as_ref()).is_some_and(|j| Arc::ptr_eq(j, job))
    }
}

#[derive(Serialize)]
struct EarlySignal {
    kind: &'static str,
    text: String,
}

/// Shape of `Progress` in `ipc/types.ts`.
#[derive(Serialize)]
struct Progress {
    stage: &'static str,
    done: u64,
    total: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    early_signal: Option<EarlySignal>,
}

impl Progress {
    fn stage(s: IngestStage, done: u64, total: u64) -> Self {
        let stage = match s {
            IngestStage::Checking => "checking",
            IngestStage::Extracting => "extracting",
            IngestStage::Hashing => "hashing",
            IngestStage::Reading => "reading",
            IngestStage::Indexing => "indexing",
            IngestStage::Threads => "threads",
            IngestStage::Sizes => "sizes",
        };
        Self {
            stage,
            done,
            total,
            early_signal: None,
        }
    }
}

impl Progress {
    fn named(stage: &'static str, done: u64, total: u64) -> Self {
        Self {
            stage,
            done,
            total,
            early_signal: None,
        }
    }
}

fn cancelled() -> String {
    error_json(&IngestError {
        kind: ErrorKind::Cancelled,
        title: "Cancelled".into(),
        guidance: "Opening was cancelled.".into(),
    })
}

/// The retention build reports five phases, each counting from zero; one 0-1000 scale keeps the bar moving forward.
fn retention_permille(phase: heap_core::retention::Phase, done: u64, total: u64) -> u64 {
    use heap_core::retention::Phase::*;
    let (from, span) = match phase {
        Edges => (0, 200),
        Dfs => (200, 150),
        Predecessors => (350, 150),
        Dominators => (500, 350),
        Sizes => (850, 150),
    };
    from + (span * done.min(total)).checked_div(total).unwrap_or(0)
}

/// Everything the story needs, before it shows: what each object keeps alive, then the leak detectors. A failed
/// size build is not fatal: the views compute what they need later, as before.
fn prepare(dump: &HeapDump, send: &dyn Fn(Progress), cancel: &AtomicBool) -> Cmd<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    send(Progress::named("retention", 0, 1));
    let _ = dump.build_retention_cancellable(
        &|ph, d, t| {
            send(Progress::named(
                "retention",
                retention_permille(ph, d, t),
                1000,
            ))
        },
        cancel,
    );
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    send(Progress::named("detectors", 0, 1));
    let _ = dump.findings();
    Ok(())
}

fn error_json(e: &IngestError) -> String {
    serde_json::to_string(e).unwrap_or_else(|_| e.to_string())
}

type Cmd<T> = Result<T, String>;

fn current(state: &AppState) -> Cmd<Arc<HeapDump>> {
    state
        .dump
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "No heap dump is open.".to_string())
}

/// The full heap: now if it is in, else once the background open after a cached reopen installs it.
async fn live(state: &AppState) -> Cmd<Arc<HeapDump>> {
    let none = || "No heap dump is open.".to_string();
    if let Some(d) = state.dump.lock().unwrap().clone() {
        return Ok(d);
    }
    let mut rx = state.live.lock().unwrap().clone().ok_or_else(none)?;
    let got = rx.wait_for(|d| d.is_some()).await.map(|d| d.clone());
    got.ok().flatten().ok_or_else(none)
}

/// The saved summary, while it stands in for a full heap that is still loading.
fn summary_only(state: &AppState) -> Option<Arc<cache::Summary>> {
    if state.dump.lock().unwrap().is_some() {
        return None;
    }
    state.summary.lock().unwrap().clone()
}

fn json<T: Serialize>(t: T) -> Cmd<serde_json::Value> {
    serde_json::to_value(t).map_err(|e| e.to_string())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Cmd<T> + Send + 'static) -> Cmd<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

/// Where the cache goes when the dump's folder can't be written: `<root>/workspaces/<stamp key>/heapai`.
fn cache_dir(path: &Path, stamp: &heap_ingest::sidecar::Stamp, ws_root: &Path) -> PathBuf {
    let ws = ws_root
        .join("workspaces")
        .join(heap_ingest::sidecar::fallback_key(stamp));
    heap_ingest::sidecar::dir_for(path, &ws)
}

/// Build and save what the screens show, keyed to the file the user opened (the archive for .gz/.zip).
fn write_cache(
    dump: &HeapDump,
    card: &DumpCard,
    path: &Path,
    ws_root: &Path,
    settings: serde_json::Value,
) -> std::io::Result<()> {
    let mut stamp = heap_ingest::sidecar::stamp_of(path, settings)?;
    stamp.full_sha = card.sha256.clone();
    let summary = serde_json::to_value(cache::build(dump, card))?;
    let dir = cache_dir(path, &stamp, ws_root);
    // The whole analysis too, so a reopen is complete at once. Not for archives: the state points into the
    // extracted file, not the one the user opened. Best effort: without it, a reopen falls back to the summary.
    if dump.retention_ready() && dump.path() == path {
        if let Err(e) = dump.save_state(&dir) {
            eprintln!("full analysis not saved: {e}");
        }
    }
    heap_ingest::sidecar::write(&dir, &stamp, &summary)
}

/// The whole saved analysis of an unchanged dump, if there is one; call after a summary hit.
fn open_state_for(path: &Path, state: &AppState, root: &Path) -> Option<HeapDump> {
    let stamp = heap_ingest::sidecar::stamp_of(path, cache_settings(state, root)).ok()?;
    HeapDump::open_state(path, &cache_dir(path, &stamp, root))
        .ok()
        .flatten()
}

/// Best effort, off the open's path: a cache that can't be written only costs the next open its speed.
/// Writes only while `job` is still the open session; delete and newer opens replace the job first.
fn write_cache_if_current(
    state: &AppState,
    job: &Arc<AtomicBool>,
    dump: &HeapDump,
    card: &DumpCard,
    path: &Path,
    ws_root: &Path,
    settings: serde_json::Value,
) -> std::io::Result<()> {
    let _held = state.cache_lock.lock().unwrap();
    if !state.is_current(job) {
        return Ok(());
    }
    write_cache(dump, card, path, ws_root, settings)
}

fn save_cache(
    app: tauri::AppHandle,
    job: Arc<AtomicBool>,
    dump: Arc<HeapDump>,
    card: DumpCard,
    path: PathBuf,
    settings: serde_json::Value,
) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let root = workspace::root();
        if let Err(e) = write_cache_if_current(&state, &job, &dump, &card, &path, &root, settings) {
            eprintln!("analysis cache not saved: {e}");
        }
    });
}

/// The settings a saved summary must have been made under; known before the dump is opened.
fn cache_settings(state: &AppState, root: &Path) -> serde_json::Value {
    let set = state.sources.lock().unwrap().clone();
    let s = load_settings(root);
    let (pkgs, _) = effective_packages(&s.app_packages, set.as_deref());
    cache::settings(pkgs.as_deref(), s.mask_all)
}

type LiveSender = tokio::sync::watch::Sender<Option<Arc<HeapDump>>>;

/// A reopen of an unchanged dump: install its saved summary and return the saved report, or `None` on any miss.
fn open_cached(
    path: &Path,
    state: &AppState,
    job: &Arc<AtomicBool>,
    root: &Path,
) -> Option<(serde_json::Value, LiveSender)> {
    state.wait_restored();
    let stamp = heap_ingest::sidecar::stamp_of(path, cache_settings(state, root)).ok()?;
    let raw = heap_ingest::sidecar::read(&cache_dir(path, &stamp, root), &stamp)?;
    let summary: cache::Summary = serde_json::from_value(raw).ok()?;
    let report = summary.report.clone();
    let (tx, rx) = tokio::sync::watch::channel(None);
    let current = state.job.lock().unwrap();
    if !current.as_ref().is_some_and(|j| Arc::ptr_eq(j, job)) {
        return None;
    }
    *state.dump.lock().unwrap() = None;
    *state.card.lock().unwrap() = None;
    *state.summary.lock().unwrap() = Some(Arc::new(summary));
    *state.live.lock().unwrap() = Some(rx);
    *state.dump_path.lock().unwrap() = Some(path.to_path_buf());
    *state.ws.lock().unwrap() = None;
    Some((report, tx))
}

/// The background open finished: swap the full heap in for the summary, unless a newer open replaced this job
/// (then the dump is dropped, and dropping `tx` tells anyone waiting that it is not coming).
fn install_live(
    state: &AppState,
    job: &Arc<AtomicBool>,
    dump: HeapDump,
    opened: Option<(DumpCard, Option<Workspace>)>,
    tx: LiveSender,
) {
    dump.set_mask_all(load_settings(&workspace::root()).mask_all);
    let dump = Arc::new(dump);
    {
        let current = state.job.lock().unwrap();
        if !current.as_ref().is_some_and(|j| Arc::ptr_eq(j, job)) {
            return;
        }
        *state.dump.lock().unwrap() = Some(dump.clone());
        *state.summary.lock().unwrap() = None;
        *state.live.lock().unwrap() = None;
        if let Some((card, ws)) = opened {
            *state.card.lock().unwrap() = Some(card);
            *state.ws.lock().unwrap() = ws;
        }
        apply_app_packages(state);
    }
    let _ = tx.send(Some(dump));
}

/// The bar only moves forward: stages that report several phases restart their own counts.
#[derive(Default)]
struct Rising(std::sync::atomic::AtomicU64);

impl Rising {
    fn next(&self, pct: u64) -> u64 {
        self.0.fetch_max(pct, Ordering::Relaxed).max(pct)
    }
}

/// One percentage across the background open's stages, weighted by how long each takes on a large dump.
fn background_pct(stage: &str, done: u64, total: u64) -> u64 {
    let (from, span) = match stage {
        "checking" => (0, 14),
        "extracting" | "hashing" | "reading" => (14, 14),
        "indexing" | "threads" | "sizes" => (28, 25),
        "retention" => (53, 45),
        _ => (98, 2),
    };
    from + (span * done.min(total)).checked_div(total).unwrap_or(0)
}

/// The full open behind a cached reopen, on its own thread, under the same cancel flag as the open.
fn open_in_background(
    app: tauri::AppHandle,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    ch: tauri::ipc::Channel<Progress>,
    tx: LiveSender,
) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        // A replaced job keeps running until its next cancel check; its progress must not reach the new session.
        let rising = Rising::default();
        let send = |p: Progress| {
            if state.is_current(&cancel) {
                let pct = rising.next(background_pct(p.stage, p.done, p.total));
                let _ = ch.send(Progress::named("background", pct, 100));
            }
        };
        let root = privacy::workspace::root();
        let progress = |s, d, t| send(Progress::stage(s, d, t));
        let opts = IngestOptions {
            root: &root,
            ram: RamInfo::current(),
            limits: Limits::default(),
            free_disk: heap_ingest::reuse::free_disk(&root),
            progress: &progress,
            cancel: &cancel,
        };
        let ok = match heap_ingest::open(&path, &opts) {
            Ok(o) if prepare(&o.dump, &send, &cancel).is_ok() => {
                let card = o.card.clone();
                install_live(&state, &cancel, o.dump, Some((o.card, o.workspace)), tx);
                // The summary was there but the whole analysis wasn't (older cache, or it couldn't be saved).
                if let Some(d) = state.dump.lock().unwrap().clone() {
                    let settings = cache_settings(&state, &root);
                    save_cache(app.clone(), cancel.clone(), d, card, path.clone(), settings);
                }
                true
            }
            Ok(_) => false,
            Err(e) => {
                eprintln!("background open failed: {}", e.title);
                false
            }
        };
        // Failed while still current: the summary stays on screen, and the status bar says the rest won't come.
        if state.is_current(&cancel) {
            let stage = if ok { "done" } else { "background_failed" };
            let _ = ch.send(Progress::named(stage, 1, 1));
        }
    });
}

/// The session ends (delete): stop any background open or cache write and drop what the screens were showing.
fn forget_session(state: &AppState) {
    state.begin_job();
    *state.dump.lock().unwrap() = None;
    *state.summary.lock().unwrap() = None;
    *state.live.lock().unwrap() = None;
}

fn cancel_flag(slot: &Mutex<Option<Arc<AtomicBool>>>) {
    if let Some(j) = slot.lock().unwrap().as_ref() {
        j.store(true, Ordering::Relaxed);
    }
}

/// Forget the saved summary in both places it can live.
fn remove_cache(path: &Path, root: &Path) -> std::io::Result<()> {
    let key = heap_ingest::sidecar::stamp_of(path, serde_json::Value::Null)
        .map(|s| heap_ingest::sidecar::fallback_key(&s))
        .unwrap_or_default();
    heap_ingest::sidecar::remove(path, &root.join("workspaces").join(key))
}

#[tauri::command]
async fn open_dump(
    path: String,
    on_progress: tauri::ipc::Channel<Progress>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Cmd<serde_json::Value> {
    let cancel = state.begin_job();
    let path = PathBuf::from(path);
    let (a, p, flag) = (app.clone(), path.clone(), cancel.clone());
    let hit = blocking(move || {
        let state = a.state::<AppState>();
        Ok(open_cached(&p, &state, &flag, &privacy::workspace::root()))
    })
    .await?;
    if let Some((report, tx)) = hit {
        let (a, p) = (app.clone(), path.clone());
        let full = blocking(move || {
            Ok(open_state_for(
                &p,
                &a.state::<AppState>(),
                &privacy::workspace::root(),
            ))
        })
        .await?;
        let Some(dump) = full else {
            open_in_background(app, path, cancel, on_progress, tx);
            return Ok(report);
        };
        let card = state
            .summary
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|s| serde_json::from_value::<DumpCard>(s.card.clone()).ok());
        install_live(&state, &cancel, dump, card.map(|c| (c, None)), tx);
        // The detectors' results aren't saved; compute them off the open's path so Findings is ready soon.
        if let Some(d) = state.dump.lock().unwrap().clone() {
            std::thread::spawn(move || {
                d.findings();
            });
        }
        let _ = on_progress.send(Progress::named("done", 1, 1));
        return Ok(report);
    }
    let (flag, p, ch) = (cancel.clone(), path.clone(), on_progress.clone());
    let opened = blocking(move || {
        let root = privacy::workspace::root();
        let progress = |s, d, t| {
            let _ = ch.send(Progress::stage(s, d, t));
        };
        let opts = IngestOptions {
            root: &root,
            ram: RamInfo::current(),
            limits: Limits::default(),
            free_disk: heap_ingest::reuse::free_disk(&root),
            progress: &progress,
            cancel: &flag,
        };
        let opened = heap_ingest::open(&p, &opts).map_err(|e| error_json(&e))?;
        prepare(&opened.dump, &|p| drop(ch.send(p)), &flag)?;
        Ok(opened)
    })
    .await?;

    let heap_ingest::Opened {
        dump,
        card,
        hashing,
        workspace: ingest_ws,
    } = opened;
    let dump = Arc::new(dump);
    let report = dump.report(25);
    // Crash-site text comes from the dump: redact like the card text, send as data only.
    let signal = dump.crash_site().map(|c| {
        privacy::redact(
            &format!("{}: {}", c.thread, c.reason),
            &privacy::Ctx::default(),
        )
        .text
    });
    dump.set_mask_all(load_settings(&workspace::root()).mask_all);
    let dump_for_cache = dump.clone();
    // Re-check and write under the job lock so a stale job can never overwrite a newer one.
    {
        let job = state.job.lock().unwrap();
        if !job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &cancel)) {
            return Err(error_json(&IngestError {
                kind: ErrorKind::Cancelled,
                title: "Cancelled".into(),
                guidance: "A newer file was opened instead.".into(),
            }));
        }
        *state.dump.lock().unwrap() = Some(dump);
        *state.card.lock().unwrap() = Some(card.clone());
        *state.dump_path.lock().unwrap() = Some(path.clone());
        *state.summary.lock().unwrap() = None;
        *state.live.lock().unwrap() = None;
        apply_app_packages(&state);
        save_cache(
            app.clone(),
            cancel.clone(),
            dump_for_cache.clone(),
            card.clone(),
            path.clone(),
            cache_settings(&state, &workspace::root()),
        );
        // An archive's workspace is keyed by the extracted dump, not the archive file, so hashing
        // the path again would pick a different (empty) workspace for delete, reveal and export.
        *state.ws.lock().unwrap() = ingest_ws;
    }
    // Warm start: hashing a multi-GB dump must not stall the first reveal.
    let (ws, dp, warm) = (state.ws.clone(), state.dump_path.clone(), path.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let _ = cached_workspace(&ws, &dp, &warm);
    });
    if let Some(text) = signal {
        let _ = on_progress.send(Progress {
            early_signal: Some(EarlySignal {
                kind: "crash_site",
                text,
            }),
            ..Progress::stage(IngestStage::Threads, 1, 1)
        });
    }
    let _ = on_progress.send(Progress {
        stage: "done",
        done: 1,
        total: 1,
        early_signal: None,
    });
    if let Some(h) = hashing {
        std::thread::spawn(move || {
            let Some(sha) = h.join().ok().flatten() else {
                return;
            };
            let state = app.state::<AppState>();
            if !state.is_current(&cancel) {
                return;
            }
            // finish_hash writes to disk: do it on a copy, outside the locks.
            let mut card = card;
            // Best effort: the sha only enables reuse next time.
            if heap_ingest::finish_hash(&privacy::workspace::root(), &path, &sha, &mut card)
                .is_err()
            {
                return;
            }
            let job = state.job.lock().unwrap();
            if job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &cancel)) {
                *state.card.lock().unwrap() = Some(card);
            }
        });
    }
    json(report)
}

#[tauri::command]
fn cancel_analysis(state: tauri::State<'_, AppState>) {
    cancel_flag(&state.job);
}

/// Cancels a source add only: a heap still loading in the background keeps going.
#[tauri::command]
fn cancel_source_add(state: tauri::State<'_, AppState>) {
    cancel_flag(&state.clone_job);
}

#[tauri::command]
fn dump_card(state: tauri::State<'_, AppState>) -> Option<serde_json::Value> {
    if let Some(c) = state.card.lock().unwrap().as_ref() {
        return serde_json::to_value(c).ok();
    }
    summary_only(&state).map(|s| s.card.clone())
}

#[tauri::command]
async fn histogram(
    filter: Option<String>,
    top: Option<usize>,
    state: tauri::State<'_, AppState>,
) -> Cmd<serde_json::Value> {
    let dump = live(&state).await?;
    blocking(move || {
        let f = filter.unwrap_or_default().to_lowercase();
        json(
            dump.histogram()
                .into_iter()
                .filter(|r| f.is_empty() || r.class_name.to_lowercase().contains(&f))
                .take(top.unwrap_or(500).min(5000))
                .collect::<Vec<HistogramRow>>(),
        )
    })
    .await
}

#[tauri::command]
async fn histogram_page(
    q: HistogramQuery,
    state: tauri::State<'_, AppState>,
) -> Cmd<serde_json::Value> {
    if q.limit > 1000 {
        return Err("limit is at most 1000.".into());
    }
    if let Some(page) = summary_only(&state).and_then(|s| cache::histogram_page_from(&s, &q)) {
        return Ok(page);
    }
    let dump = live(&state).await?;
    blocking(move || json(dump.histogram_page(&q))).await
}

#[tauri::command]
async fn object_summary(
    ids: Vec<u64>,
    state: tauri::State<'_, AppState>,
) -> Cmd<Vec<ObjectSummary>> {
    if ids.len() > 500 {
        return Err("at most 500 ids per call.".into());
    }
    let dump = live(&state).await?;
    blocking(move || Ok(dump.object_summaries(&ids))).await
}

#[tauri::command]
async fn object_fields(
    id: u64,
    offset: usize,
    limit: usize,
    state: tauri::State<'_, AppState>,
) -> Cmd<FieldPage> {
    let dump = live(&state).await?;
    blocking(move || {
        dump.object_fields(id, offset, limit.min(500))
            .ok_or_else(|| format!("No object with id {id}."))
    })
    .await
}

#[tauri::command]
async fn object_entries(
    id: u64,
    offset: usize,
    limit: usize,
    state: tauri::State<'_, AppState>,
) -> Cmd<Option<heap_core::collections::EntryPage>> {
    let dump = live(&state).await?;
    blocking(move || Ok(dump.collection_page(id, offset, limit.min(500)))).await
}

#[tauri::command]
async fn threads(state: tauri::State<'_, AppState>) -> Cmd<serde_json::Value> {
    if let Some(s) = summary_only(&state) {
        return Ok(s.threads.clone());
    }
    let dump = live(&state).await?;
    blocking(move || json(dump.threads())).await
}

#[tauri::command]
async fn thread_overview(state: tauri::State<'_, AppState>) -> Cmd<serde_json::Value> {
    if let Some(s) = summary_only(&state) {
        return Ok(s.thread_overview.clone());
    }
    let dump = live(&state).await?;
    blocking(move || json(dump.thread_overview())).await
}

#[tauri::command]
async fn thread_stack(serial: u32, state: tauri::State<'_, AppState>) -> Cmd<serde_json::Value> {
    if let Some(st) = summary_only(&state).and_then(|s| s.stacks.get(&serial).cloned()) {
        return Ok(st);
    }
    let dump = live(&state).await?;
    blocking(move || {
        dump.thread_stack(serial)
            .ok_or_else(|| format!("No thread with serial {serial}."))
            .and_then(json)
    })
    .await
}

#[derive(Serialize)]
struct SerialStack {
    serial: u32,
    #[serde(flatten)]
    stack: ThreadStack,
}

/// Many stacks in one round trip (the flow map); unknown serials are omitted.
#[tauri::command]
async fn thread_stacks(
    serials: Vec<u32>,
    state: tauri::State<'_, AppState>,
) -> Cmd<serde_json::Value> {
    if serials.len() > 500 {
        return Err(format!(
            "Too many stacks requested at once ({}, at most 500).",
            serials.len()
        ));
    }
    // From the summary only when it has every stack asked for; the rest of a huge dump's threads need the heap.
    if let Some(s) =
        summary_only(&state).filter(|s| serials.iter().all(|n| s.stacks.contains_key(n)))
    {
        let rows = serials.iter().map(|n| {
            let mut v = s.stacks[n].clone();
            if let Some(o) = v.as_object_mut() {
                o.insert("serial".into(), (*n).into());
            }
            v
        });
        return Ok(serde_json::Value::Array(rows.collect()));
    }
    let dump = live(&state).await?;
    blocking(move || {
        json(
            serials
                .into_iter()
                .filter_map(|serial| {
                    dump.thread_stack(serial)
                        .map(|stack| SerialStack { serial, stack })
                })
                .collect::<Vec<_>>(),
        )
    })
    .await
}

#[derive(Serialize)]
struct SourceSummary {
    root: String,
    java_files: usize,
}

type Items = Vec<(Source, Arc<SourceIndex>)>;

#[derive(Serialize)]
struct SourceRow {
    id: String,
    kind: &'static str,
    label: String,
    files: usize,
    skipped: u64,
}

fn rows(set: Option<&SourceSet>) -> Vec<SourceRow> {
    set.map_or_else(Vec::new, |s| {
        (s.items.iter())
            .map(|(src, ix)| SourceRow {
                id: src.id.clone(),
                kind: match src.spec {
                    SourceSpec::Folder { .. } => "folder",
                    SourceSpec::Git { .. } => "git",
                    SourceSpec::Archive { .. } => "archive",
                },
                label: src.label.clone(),
                files: ix.len(),
                skipped: src.skipped,
            })
            .collect()
    })
}

/// "Your code": the user's setting, else the packages in the connected sources, else (None) the engine's guess.
fn effective_packages(
    setting: &[String],
    sources: Option<&SourceSet>,
) -> (Option<Vec<String>>, &'static str) {
    if !setting.is_empty() {
        return (Some(setting.to_vec()), "setting");
    }
    // A real project declares hundreds of packages: collapse them to their common prefixes, as inference does.
    let declared: Vec<String> = sources
        .map(SourceSet::packages)
        .unwrap_or_default()
        .into_iter()
        .map(|p| format!("{p}.X"))
        .collect();
    let collapsed = heap_core::threads::infer_app_packages(declared.iter().map(String::as_str));
    if collapsed.is_empty() {
        (None, "guessed")
    } else {
        (Some(collapsed), "sources")
    }
}

/// Tells the open dump which packages are your code; call after opening a dump and after any source change.
fn apply_app_packages(state: &AppState) -> &'static str {
    let set = state.sources.lock().unwrap().clone();
    let (pkgs, from) = effective_packages(
        &load_settings(&workspace::root()).app_packages,
        set.as_deref(),
    );
    if let Some(d) = state.dump.lock().unwrap().clone() {
        d.set_app_packages(pkgs);
    }
    from
}

#[derive(Serialize)]
struct AppPackages {
    packages: Vec<String>,
    /// "setting", "sources" or "guessed".
    source: &'static str,
}

/// Reads only: the dump already holds the applied list; a guess is inferred once and cached by the engine.
async fn app_packages_now(state: &AppState) -> Cmd<AppPackages> {
    // One statement per lock: guards in a tuple live to its end, and summary_only locks `dump` again.
    let set = state.sources.lock().unwrap().clone();
    let dump = state.dump.lock().unwrap().clone();
    let summary = summary_only(state);
    blocking(move || {
        let (_, source) = effective_packages(
            &load_settings(&workspace::root()).app_packages,
            set.as_deref(),
        );
        let packages = match (dump, summary) {
            (Some(d), _) => d.app_packages_in_use(),
            (None, Some(s)) => s.app_packages.clone(),
            (None, None) => Vec::new(),
        };
        Ok(AppPackages { packages, source })
    })
    .await
}

#[tauri::command]
async fn app_packages(state: tauri::State<'_, AppState>) -> Cmd<AppPackages> {
    app_packages_now(&state).await
}

/// An empty list means automatic. Invalid package text is refused and nothing is saved.
#[tauri::command]
async fn set_app_packages_setting(
    packages: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Cmd<AppPackages> {
    let clean = privacy::settings::clean_packages(&packages)?;
    let root = workspace::root();
    let mut s = load_settings(&root);
    s.app_packages = clean;
    privacy::settings::save(&root, &s).map_err(|e| e.to_string())?;
    apply_app_packages(&state);
    app_packages_now(&state).await
}

/// Edits the list under the lock, then persists it; an empty list means no sources. Saved sources that are not
/// loaded (dir missing, or the startup load still running) stay in the file unless `replace` is set.
fn mutate(state: &AppState, replace: bool, f: impl FnOnce(&mut Items)) -> Vec<SourceRow> {
    let rows = mutate_locked(state, replace, f);
    apply_app_packages(state);
    rows
}

fn mutate_locked(state: &AppState, replace: bool, f: impl FnOnce(&mut Items)) -> Vec<SourceRow> {
    let mut cur = state.sources.lock().unwrap();
    let mut items = cur.as_ref().map_or_else(Vec::new, |s| s.items.clone());
    let root = workspace::root();
    let live: Vec<String> = items.iter().map(|(s, _)| s.id.clone()).collect();
    f(&mut items);
    let mut list: Vec<Source> = items.iter().map(|(s, _)| s.clone()).collect();
    if !replace {
        let kept = ingest_sources::load(&root).into_iter();
        let kept = kept.filter(|s| !live.contains(&s.id) && !list.iter().any(|l| l.id == s.id));
        list.extend(kept.collect::<Vec<_>>());
    }
    if let Err(e) = ingest_sources::save(&root, &list) {
        eprintln!("sources.json not saved: {e}");
    }
    *cur = (!items.is_empty()).then(|| Arc::new(SourceSet { items }));
    rows(cur.as_deref())
}

#[tauri::command]
async fn set_source_root(path: String, state: tauri::State<'_, AppState>) -> Cmd<SourceSummary> {
    let (src, ix) = blocking(move || {
        let ix = Arc::new(SourceIndex::build(&path)?);
        let spec = SourceSpec::Folder { path };
        let none = AtomicBool::new(false);
        let src = ingest_sources::add(&workspace::root(), spec, None, &none, &|_, _| {})
            .map_err(|e| error_json(&e))?;
        Ok((src, ix))
    })
    .await?;
    let out = SourceSummary {
        root: ix.root().display().to_string(),
        java_files: ix.len(),
    };
    mutate(&state, true, |items| *items = vec![(src, ix)]);
    Ok(out)
}

#[tauri::command]
async fn frame_detail(
    serial: u32,
    frame: usize,
    state: tauri::State<'_, AppState>,
) -> Cmd<frame_detail::FrameDetail> {
    let dump = live(&state).await?;
    let set = state.sources.lock().unwrap().clone();
    let path = state.dump_path.lock().unwrap().clone();
    blocking(move || {
        frame_detail::frame_detail(&dump, path.as_deref(), set.as_deref(), serial, frame)
            .ok_or_else(|| format!("No frame {frame} on thread {serial}."))
    })
    .await
}

#[tauri::command]
async fn read_source(
    class_name: String,
    state: tauri::State<'_, AppState>,
) -> Cmd<Option<SourceFile>> {
    let set = state.sources.lock().unwrap().clone();
    match set {
        Some(set) => blocking(move || Ok(set.read_for_class(&class_name))).await,
        None => Ok(None),
    }
}

#[tauri::command]
async fn search(q: SearchQuery, state: tauri::State<'_, AppState>) -> Cmd<Vec<SearchHit>> {
    if q.limit > 200 {
        return Err("limit is at most 200.".into());
    }
    let dump = live(&state).await?;
    let set = state.sources.lock().unwrap().clone();
    blocking(move || {
        let mut hits = dump.search(&q);
        let needle = q.text.trim();
        if let (Some(set), false) = (set, needle.is_empty()) {
            hits.extend(set.search(needle, &q.scopes));
        }
        Ok(rank(hits, q.limit))
    })
    .await
}

#[derive(Deserialize)]
struct SourceFilesQuery {
    hot_only: bool,
}

#[tauri::command]
async fn list_source_files(
    q: SourceFilesQuery,
    state: tauri::State<'_, AppState>,
) -> Cmd<Vec<SourceTreeNode>> {
    let dump = live(&state).await?;
    let Some(set) = state.sources.lock().unwrap().clone() else {
        return Ok(vec![]);
    };
    blocking(move || {
        let fields = cited_fields(dump.findings());
        Ok(set.tree(
            dump.line_facts(),
            &fields,
            &|ids| dump.frame_retained(ids),
            q.hot_only,
        ))
    })
    .await
}

/// Outer class -> bytes of the largest finding citing one of its fields, so a file whose static map
/// holds the memory shows in the tree although no thread frame touches it.
fn cited_fields(r: &heap_core::detect::FindingReport) -> std::collections::HashMap<String, u64> {
    let mut m = std::collections::HashMap::new();
    for f in &r.findings {
        for c in &f.evidence {
            if let heap_core::detect::Citation::Field { class_name, .. } = c {
                let outer = class_name.split('$').next().unwrap_or(class_name);
                let b = m.entry(outer.to_string()).or_insert(0);
                *b = (*b).max(f.retained_bytes);
            }
        }
    }
    m
}

#[tauri::command]
async fn source_annotations(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Cmd<Vec<LineAnnotation>> {
    let dump = live(&state).await?;
    let Some(set) = state.sources.lock().unwrap().clone() else {
        return Ok(vec![]);
    };
    blocking(move || {
        set.annotations(&path, dump.line_facts())
            .ok_or_else(|| format!("{path} is not a file in the source folder."))
    })
    .await
}

#[tauri::command]
async fn dominators(
    parent: Option<u64>,
    offset: usize,
    limit: usize,
    state: tauri::State<'_, AppState>,
) -> Cmd<serde_json::Value> {
    if parent.is_none()
        && let Some(page) =
            summary_only(&state).and_then(|s| cache::dominators_from(&s, offset, limit))
    {
        return Ok(page);
    }
    let dump = live(&state).await?;
    blocking(move || {
        dump.dominator_children(parent, offset, limit)
            .map_err(|e| e.to_string())
            .and_then(json)
    })
    .await
}

#[tauri::command]
async fn retained_sizes(
    ids: Vec<u64>,
    state: tauri::State<'_, AppState>,
) -> Cmd<Vec<RetainedSize>> {
    if ids.len() > 500 {
        return Err("Too many objects requested at once.".into());
    }
    let dump = live(&state).await?;
    blocking(move || dump.retained_sizes(&ids).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn retention_paths(
    object_id: u64,
    max_paths: usize,
    state: tauri::State<'_, AppState>,
) -> Cmd<RetentionPaths> {
    let dump = live(&state).await?;
    blocking(move || {
        dump.retention_paths(object_id, max_paths)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Detector findings; the first call builds retention data if no view has yet.
/// Every class of your code on any thread's stack, with the file that holds it or why none does.
#[tauri::command]
async fn source_coverage(state: tauri::State<'_, AppState>) -> Cmd<Vec<source_set::Coverage>> {
    let dump = live(&state).await?;
    let set = state.sources.lock().unwrap().clone();
    blocking(move || {
        let classes: std::collections::BTreeSet<String> = (dump.threads().iter())
            .filter_map(|t| dump.thread_stack(t.serial))
            .flat_map(|st| st.frames)
            .filter(|f| f.origin == heap_core::threads::Origin::App)
            .map(|f| {
                f.frame
                    .class_name
                    .split('$')
                    .next()
                    .unwrap_or(&f.frame.class_name)
                    .to_owned()
            })
            .collect();
        let classes: Vec<String> = classes.into_iter().collect();
        Ok(match set {
            Some(s) => s.coverage(&classes),
            None => vec![],
        })
    })
    .await
}

#[tauri::command]
async fn findings_now(state: &AppState) -> Cmd<serde_json::Value> {
    if let Some(s) = summary_only(state) {
        return Ok(s.findings.clone());
    }
    let dump = live(state).await?;
    blocking(move || json(dump.findings())).await
}

#[tauri::command]
async fn findings(state: tauri::State<'_, AppState>) -> Cmd<serde_json::Value> {
    findings_now(&state).await
}

/// The user's answer to an MCP session prompt; `scope: None` denies.
#[tauri::command]
fn mcp_decide(
    id: u64,
    scope: Option<privacy::gate::Scope>,
    pending: tauri::State<'_, mcp_gate::Pending>,
) {
    pending.answer(id, scope);
}

#[derive(Serialize, Default)]
struct StartupRequest {
    dump: Option<String>,
    sources: Option<String>,
}

/// `heap-analyzer-ai <dump.hprof> [--sources <folder>]` — also what Windows passes for "Open with".
#[tauri::command]
fn startup_request() -> StartupRequest {
    let mut req = StartupRequest::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--sources" {
            req.sources = args.next();
        } else if req.dump.is_none() && !a.starts_with('-') {
            req.dump = Some(a);
        }
    }
    req
}

/// Corrupt or missing settings fall back to the defaults, which are offline.
fn load_settings(root: &Path) -> Settings {
    settings::load(root).unwrap_or_else(|e| {
        eprintln!("privacy settings unreadable, using defaults: {e}");
        Settings::default()
    })
}

/// Cached per opened dump; hashing the file happens on first use.
fn cached_workspace(
    cache: &Mutex<Option<Workspace>>,
    open_path: &Mutex<Option<PathBuf>>,
    dump_path: &Path,
) -> Cmd<Workspace> {
    if let Some(w) = cache.lock().unwrap().clone() {
        return Ok(w);
    }
    let w = Workspace::for_dump(&workspace::root(), dump_path).map_err(|e| e.to_string())?;
    // A different dump may have been opened while we hashed; don't cache a stale workspace.
    if open_path.lock().unwrap().as_deref() == Some(dump_path) {
        *cache.lock().unwrap() = Some(w.clone());
    }
    Ok(w)
}

fn reveal_target(id: u64, field: Option<&str>) -> String {
    format!(
        "0x{id:x}{}",
        field.map(|f| format!(".{f}")).unwrap_or_default()
    )
}

#[tauri::command]
async fn reveal_value(
    id: u64,
    field: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Cmd<String> {
    let dump = live(&state).await?;
    let path = state.dump_path.lock().unwrap().clone();
    let (text, reasons) = dump
        .reveal(id, field.as_deref())
        .ok_or_else(|| format!("Nothing to reveal for 0x{id:x}"))?;
    let path = path.ok_or_else(|| "No heap dump is open.".to_string())?;
    let (cache, open) = (state.ws.clone(), state.dump_path.clone());
    let ws = blocking(move || cached_workspace(&cache, &open, &path)).await?;
    audit(
        &ws,
        &AuditEvent {
            kind: AuditKind::Reveal,
            channel: Some(Channel::Ui),
            target: reveal_target(id, field.as_deref()),
            bytes: text.len() as u64,
            masked_count: 0,
            reasons,
            detail: String::new(),
        },
    )
    .map_err(|e| format!("The audit log could not be written, so the value stays hidden: {e}"))?;
    Ok(text)
}

#[tauri::command]
async fn privacy_status() -> Cmd<Settings> {
    Ok(load_settings(&workspace::root()))
}

#[tauri::command]
async fn set_offline(offline: bool, state: tauri::State<'_, AppState>) -> Cmd<Settings> {
    let root = workspace::root();
    let mut s = load_settings(&root);
    s.offline = offline;
    let ev = AuditEvent {
        kind: AuditKind::Setting,
        channel: Some(Channel::Ui),
        target: "offline".into(),
        bytes: 0,
        masked_count: 0,
        reasons: vec![],
        detail: format!("offline={}", if offline { "on" } else { "off" }),
    };
    // Audit first so a failed audit leaves the setting unchanged (fails closed).
    audit_global(&root, &ev).map_err(|e| e.to_string())?;
    let ws = state.ws.lock().unwrap().clone();
    if let Some(ws) = ws {
        audit(&ws, &ev).map_err(|e| e.to_string())?;
    }
    settings::save(&root, &s).map_err(|e| e.to_string())?;
    Ok(s)
}

#[tauri::command]
async fn delete_analysis(state: tauri::State<'_, AppState>) -> Cmd<()> {
    let path = state.dump_path.lock().unwrap().clone();
    let path = path.ok_or_else(|| "No heap dump is open.".to_string())?;
    let (cache, open) = (state.ws.clone(), state.dump_path.clone());
    let ws = blocking(move || cached_workspace(&cache, &open, &path)).await?;
    // An archive's extracted dump lives in the workspace and is memory-mapped while open; Windows
    // refuses to delete a mapped file, so unmap it first. Path and workspace stay for a retry.
    // shortcut: a command still holding the Arc keeps the map alive, so delete can fail once
    // while it finishes; good enough until a job lock serialises commands.
    // Also stops a background open or cache write, so neither can bring the session back afterwards.
    forget_session(&state);
    if let Some(p) = state.dump_path.lock().unwrap().clone() {
        let _held = state.cache_lock.lock().unwrap();
        // The sidecar is best effort: it must never stand in the way of the secure delete below.
        if let Err(e) = remove_cache(&p, &workspace::root()) {
            eprintln!("analysis cache not removed: {e}");
        }
    }
    blocking(move || {
        secure_delete(&workspace::root(), &ws.key)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await?;
    // Only after the delete succeeded: a failed one leaves the session usable for a retry.
    *state.dump_path.lock().unwrap() = None;
    *state.ws.lock().unwrap() = None;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum AnchorResult {
    Anchor(code_index::CodeAnchor),
    Unresolved(String),
}

#[tauri::command]
async fn code_anchor(
    class_name: String,
    member: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Cmd<AnchorResult> {
    let set = state.sources.lock().unwrap().clone();
    let Some(set) = set else {
        return Ok(AnchorResult::Unresolved("no source folder chosen".into()));
    };
    blocking(move || {
        Ok(match set.anchor(&class_name, member.as_deref()) {
            Ok(a) => AnchorResult::Anchor(a),
            // "No source" while a file of that name is there: say which file, not "a library".
            Err(u) if u.reason.starts_with("no source") => {
                AnchorResult::Unresolved(set.why_missing(&class_name).unwrap_or(u.reason))
            }
            Err(u) => AnchorResult::Unresolved(u.reason),
        })
    })
    .await
}

#[tauri::command]
async fn definition(
    path: String,
    line: u32,
    col: u32,
    state: tauri::State<'_, AppState>,
) -> Cmd<Vec<code_index::Target>> {
    let set = state.sources.lock().unwrap().clone();
    match set {
        Some(set) => blocking(move || Ok(set.definition(&path, line, col))).await,
        None => Ok(vec![]),
    }
}

#[tauri::command]
async fn references(
    path: String,
    line: u32,
    col: u32,
    state: tauri::State<'_, AppState>,
) -> Cmd<Vec<code_index::Target>> {
    let set = state.sources.lock().unwrap().clone();
    match set {
        Some(set) => blocking(move || Ok(set.references(&path, line, col))).await,
        None => Ok(vec![]),
    }
}

/// A file of the source folder by its relative path; only indexed files are read.
#[tauri::command]
async fn read_source_path(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Cmd<Option<SourceFile>> {
    let set = state.sources.lock().unwrap().clone();
    match set {
        Some(set) => blocking(move || Ok(set.read_path(&path))).await,
        None => Ok(None),
    }
}

#[tauri::command]
async fn add_source(
    spec: SourceSpec,
    token: Option<String>,
    remember: bool,
    on_progress: tauri::ipc::Channel<Progress>,
    state: tauri::State<'_, AppState>,
) -> Cmd<Vec<SourceRow>> {
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(old) = state.clone_job.lock().unwrap().replace(cancel.clone()) {
        old.store(true, Ordering::Relaxed);
    }
    let (src, ix) = blocking(move || {
        let host = match &spec {
            SourceSpec::Git { url, .. } => Some(host_of(url)),
            _ => None,
        };
        let given = token.filter(|t| !t.is_empty());
        let used = (given.clone()).or_else(|| host.as_deref().and_then(git::token_for));
        let progress = |d, t| {
            let _ = on_progress.send(Progress::stage(IngestStage::Extracting, d, t));
        };
        let root = workspace::root();
        let src = ingest_sources::add(&root, spec, used.as_deref(), &cancel, &progress)
            .map_err(|e| error_json(&e))?;
        let ix = Arc::new(SourceIndex::build(&src.dir.to_string_lossy())?);
        // Only after the add fully worked; a keychain failure must not fail it (the token was used once).
        if let (true, Some(t), Some(h)) = (remember, &given, &host) {
            let _ = git::remember_token(h, t);
        }
        Ok((src, ix))
    })
    .await?;
    Ok(mutate(&state, false, |items| {
        match items.iter().position(|(s, _)| s.id == src.id) {
            // Re-adding the same spec refreshes it in place, keeping its priority.
            Some(i) => items[i] = (src, ix),
            None => items.push((src, ix)),
        }
    }))
}

#[tauri::command]
async fn remove_source(id: String, state: tauri::State<'_, AppState>) -> Cmd<Vec<SourceRow>> {
    let mut gone = None;
    let out = mutate(&state, false, |items| {
        if let Some(i) = items.iter().position(|(s, _)| s.id == id) {
            gone = Some(items.remove(i).0);
        }
    });
    if let Some(src) = gone {
        blocking(move || {
            ingest_sources::remove_dir(&workspace::root(), &src).map_err(|e| e.to_string())
        })
        .await?;
    }
    Ok(out)
}

#[tauri::command]
fn move_source(id: String, up: bool, state: tauri::State<'_, AppState>) -> Vec<SourceRow> {
    mutate(&state, false, |items| {
        if let Some(i) = items.iter().position(|(s, _)| s.id == id) {
            let j = if up { i.checked_sub(1) } else { Some(i + 1) };
            if let Some(j) = j.filter(|&j| j < items.len()) {
                items.swap(i, j);
            }
        }
    })
}

#[tauri::command]
fn list_sources(state: tauri::State<'_, AppState>) -> Vec<SourceRow> {
    rows(state.sources.lock().unwrap().as_deref())
}

#[tauri::command]
async fn forget_token(host: String) -> Cmd<()> {
    blocking(move || git::forget_token(&host).map_err(|e| error_json(&e))).await
}

/// Confirmed AI suggestions saved for this dump, labelled "provider · model · playbook"; none if unreadable.
/// Runs inside `blocking`: the first use of a workspace may hash the dump.
fn export_ai(
    cache: &Mutex<Option<Workspace>>,
    open: &Mutex<Option<PathBuf>>,
) -> Vec<(String, heap_core::verify::Confirmed)> {
    let Some(path) = open.lock().unwrap().clone() else {
        return vec![];
    };
    cached_workspace(cache, open, &path)
        .ok()
        .and_then(|ws| ai_core::store::load(&ws.dir).ok())
        .map(|a| {
            a.suggestions
                .into_iter()
                .map(|s| {
                    (
                        format!("{} · {} · {}", s.connection, s.model, s.playbook),
                        s.confirmed,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn render_export(
    dump: &HeapDump,
    format: Format,
    preset: Preset,
    ai: &[(String, heap_core::verify::Confirmed)],
) -> report::Rendered {
    let findings = dump.findings();
    let values = match format {
        Format::Csv => dump.export_values(
            &report::cited_objects(findings),
            report::masks_values(preset),
        ),
        _ => vec![],
    };
    let (summary, crash) = (dump.summary(), dump.crash_site());
    let input = report::Input {
        summary: &summary,
        crash: crash.as_ref(),
        findings,
        values: &values,
        mask_all: load_settings(&workspace::root()).mask_all,
        ai,
    };
    report::render(&input, format, preset)
}

/// Exactly the text `export_save` would write, for the preview (FR-RPT J8 step 3).
#[tauri::command]
async fn export_preview(
    format: Format,
    preset: Preset,
    state: tauri::State<'_, AppState>,
) -> Cmd<report::Rendered> {
    let dump = live(&state).await?;
    let (cache, open) = (state.ws.clone(), state.dump_path.clone());
    blocking(move || {
        Ok(render_export(
            &dump,
            format,
            preset,
            &export_ai(&cache, &open),
        ))
    })
    .await
}

/// Audit row target, e.g. `jira/customer_safe`.
fn export_target(format: Format, preset: Preset) -> String {
    let name = |v: serde_json::Value| v.as_str().unwrap_or_default().to_string();
    format!(
        "{}/{}",
        name(serde_json::json!(format)),
        name(serde_json::json!(preset))
    )
}

/// An export is an egress: the audit row comes first, and nothing is written if it fails.
fn audited_write(
    audit: impl FnOnce() -> Result<(), String>,
    write: impl FnOnce() -> std::io::Result<()>,
) -> Cmd<()> {
    audit()
        .map_err(|e| format!("The audit log could not be written, so nothing was saved: {e}"))?;
    write().map_err(|e| format!("The file could not be saved: {e}"))
}

/// FR-RPT-09: the path comes only from the native Save dialog, opened here, never from the webview.
/// Returns the saved file's name, or `None` when the user cancelled.
#[tauri::command]
async fn export_save(
    format: Format,
    preset: Preset,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Cmd<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let dump = live(&state).await?;
    let dump_path = state.dump_path.lock().unwrap().clone();
    let dump_path = dump_path.ok_or_else(|| "No heap dump is open.".to_string())?;
    let (cache, open) = (state.ws.clone(), state.dump_path.clone());
    let out = blocking(move || {
        Ok(render_export(
            &dump,
            format,
            preset,
            &export_ai(&cache, &open),
        ))
    })
    .await?;
    let ext = format.extension();
    let picked = blocking(move || {
        Ok(app
            .dialog()
            .file()
            .add_filter("Report", &[ext])
            .set_file_name(format!("heap-report.{ext}"))
            .blocking_save_file())
    })
    .await?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (cache, open) = (state.ws.clone(), state.dump_path.clone());
    let detail = name.clone();
    blocking(move || {
        let ws = cached_workspace(&cache, &open, &dump_path)?;
        let ev = AuditEvent {
            kind: AuditKind::Egress,
            channel: Some(Channel::Export),
            target: export_target(format, preset),
            bytes: out.text.len() as u64,
            masked_count: out.masked_count,
            reasons: out.reasons,
            // The file name only: the full path can name the user.
            detail,
        };
        audited_write(
            || audit(&ws, &ev).map_err(|e| e.to_string()),
            || std::fs::write(&path, out.text),
        )
    })
    .await?;
    Ok(Some(name))
}

/// Saves the AI analysis report as Markdown; same rules as `export_save`: native dialog, audit first.
#[tauri::command]
async fn ai_analysis_save(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Cmd<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let (text, masked_count, reasons) = ai::analysis_markdown(&state).await?;
    let dump_path = state.dump_path.lock().unwrap().clone();
    let dump_path = dump_path.ok_or_else(|| "No heap dump is open.".to_string())?;
    let picked = blocking(move || {
        Ok(app
            .dialog()
            .file()
            .add_filter("Markdown", &["md"])
            .set_file_name("heap-ai-analysis.md")
            .blocking_save_file())
    })
    .await?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (cache, open) = (state.ws.clone(), state.dump_path.clone());
    let detail = name.clone();
    blocking(move || {
        let ws = cached_workspace(&cache, &open, &dump_path)?;
        let ev = AuditEvent {
            kind: AuditKind::Egress,
            channel: Some(Channel::Export),
            target: "ai-analysis/md".into(),
            bytes: text.len() as u64,
            masked_count,
            reasons,
            // The file name only: the full path can name the user.
            detail,
        };
        audited_write(
            || audit(&ws, &ev).map_err(|e| e.to_string()),
            || std::fs::write(&path, text),
        )
    })
    .await?;
    Ok(Some(name))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .manage(mcp_gate::Pending::default())
        .manage(ai::AiRuntime::default())
        .invoke_handler(tauri::generate_handler![
            open_dump,
            app_packages,
            set_app_packages_setting,
            histogram,
            histogram_page,
            object_summary,
            object_fields,
            object_entries,
            frame_detail,
            threads,
            thread_overview,
            thread_stack,
            thread_stacks,
            set_source_root,
            read_source,
            search,
            list_source_files,
            source_annotations,
            startup_request,
            cancel_analysis,
            cancel_source_add,
            dump_card,
            reveal_value,
            privacy_status,
            set_offline,
            delete_analysis,
            code_anchor,
            definition,
            references,
            read_source_path,
            dominators,
            retained_sizes,
            retention_paths,
            findings,
            mcp_decide,
            add_source,
            remove_source,
            move_source,
            list_sources,
            forget_token,
            ai::ai_status,
            ai::ai_connections,
            ai::ai_detect,
            ai::ai_save_connection,
            ai::ai_remove_connection,
            ai::ai_probe,
            ai::ai_set_active,
            ai::ai_preview,
            ai::ai_run,
            ai::ai_cancel,
            ai::ai_state,
            ai::ai_set_budget,
            ai::ai_override,
            export_preview,
            export_save,
            ai_analysis_save,
            source_coverage,
            ai::ai_analysis_markdown,
            ai::ai_chat_clear
        ])
        .setup(|app| {
            tauri::async_runtime::spawn(mcp_gate::serve(app.handle().clone()));
            // Off the main thread so startup is never blocked or failed by housekeeping.
            std::thread::spawn(|| {
                let root = workspace::root();
                let days = load_settings(&root).purge_days;
                if let Err(e) = auto_purge(&root, days, None) {
                    eprintln!("auto-purge failed: {e}");
                }
                sweep_scratch(
                    &std::env::temp_dir(),
                    std::time::Duration::from_secs(24 * 3600),
                );
            });
            // Saved sources load in the background; a folder chosen meanwhile wins.
            let handle = app.handle().clone();
            app.state::<AppState>().begin_restore();
            std::thread::spawn(move || {
                // Ends the restore however this thread ends, so a reopen never waits on a panicked thread.
                struct Done(tauri::AppHandle);
                impl Drop for Done {
                    fn drop(&mut self) {
                        self.0.state::<AppState>().end_restore();
                        let _ = tauri::Emitter::emit(&self.0, "sources-restored", ());
                    }
                }
                let _done = Done(handle.clone());
                let items: Items = ingest_sources::load(&workspace::root())
                    .into_iter()
                    .filter(|s| s.dir.is_dir())
                    .filter_map(|s| {
                        let ix = SourceIndex::build(&s.dir.to_string_lossy()).ok()?;
                        Some((s, Arc::new(ix)))
                    })
                    .collect();
                let state = handle.state::<AppState>();
                let mut cur = state.sources.lock().unwrap();
                // Merge, don't discard: sources added while this ran stay first.
                let mut all = cur.as_ref().map_or_else(Vec::new, |s| s.items.clone());
                let fresh: Items = (items.into_iter())
                    .filter(|(s, _)| !all.iter().any(|(a, _)| a.id == s.id))
                    .collect();
                all.extend(fresh);
                *cur = (!all.is_empty()).then(|| Arc::new(SourceSet { items: all }));
                drop(cur);
                apply_app_packages(&state);
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start Heap-Analyzer AI");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dump_is_ready_before_the_story_shows_sizes_then_findings() {
        use heap_core::format::sub;
        use heap_core::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let a = b.prim_array(8, 64);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        let path = std::env::temp_dir().join(format!("prepare-{}.hprof", std::process::id()));
        std::fs::write(&path, b.bytes()).unwrap();
        let dump = heap_core::HeapDump::open(&path).unwrap();
        let stages = std::cell::RefCell::new(Vec::new());
        prepare(
            &dump,
            &|p: Progress| {
                let mut s = stages.borrow_mut();
                if s.last() != Some(&p.stage) {
                    s.push(p.stage);
                }
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(
            dump.retention_ready(),
            "sizes are built before the story asks"
        );
        assert_eq!(*stages.borrow(), ["retention", "detectors"]);
        // A cancelled open stops before the detectors.
        let dump2 = heap_core::HeapDump::open(&path).unwrap();
        assert!(prepare(&dump2, &|_| {}, &AtomicBool::new(true)).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn full_open_writes_cache_and_mask_change_misses() {
        use heap_core::retention::testdump::DumpBuilder;
        use heap_ingest::sidecar;
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let a = b.prim_array(8, 64);
        b.root(0x01, a);
        let root = std::env::temp_dir().join(format!("write-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let p = root.join("app.hprof");
        std::fs::write(&p, b.bytes()).unwrap();
        let d = heap_core::HeapDump::open(&p).unwrap();
        let card = heap_ingest::precheck::DumpCard {
            file_name: "app.hprof".into(),
            file_size: 1,
            compressed_size: None,
            format: "hprof".into(),
            id_size: 8,
            captured_at_ms: 0,
            sha256: None,
            pid: None,
            jvm_version: None,
            main_class: None,
            ram: heap_ingest::precheck::RamVerdict::Fits { need: 1 },
            warnings: vec![],
        };
        let st = AppState::default();
        write_cache(
            &d,
            &card,
            &p,
            &root.join("ws"),
            cache_settings(&st, &root.join("ws")),
        )
        .unwrap();
        let dir = root.join("app.hprof.heapai");
        assert!(dir.join("stamp.json").exists());
        let plain = sidecar::stamp_of(&p, cache_settings(&st, &root.join("ws"))).unwrap();
        let masked = sidecar::stamp_of(&p, cache::settings(None, true)).unwrap();
        assert!(sidecar::read(&dir, &plain).is_some());
        assert!(sidecar::read(&dir, &masked).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A small dump in its own folder, with a cache written for it; returns (folder, dump path).
    fn cached_dump(name: &str) -> (PathBuf, PathBuf) {
        use heap_core::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let a = b.prim_array(8, 64);
        b.root(0x01, a);
        let root = std::env::temp_dir().join(format!("hit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let p = root.join("app.hprof");
        std::fs::write(&p, b.bytes()).unwrap();
        let d = heap_core::HeapDump::open(&p).unwrap();
        let st = AppState::default();
        write_cache(&d, &test_card(), &p, &root, cache_settings(&st, &root)).unwrap();
        (root, p)
    }

    fn test_card() -> DumpCard {
        DumpCard {
            file_name: "app.hprof".into(),
            file_size: 1,
            compressed_size: None,
            format: "hprof".into(),
            id_size: 8,
            captured_at_ms: 0,
            sha256: None,
            pid: None,
            jvm_version: None,
            main_class: None,
            ram: heap_ingest::precheck::RamVerdict::Fits { need: 1 },
            warnings: vec![],
        }
    }

    fn run<F: std::future::Future>(f: F) -> F::Output {
        tauri::async_runtime::block_on(f)
    }

    #[test]
    fn hit_serves_summary_then_swaps_in_live() {
        let (root, p) = cached_dump("swap");
        let st = AppState::default();
        let job = st.begin_job();
        let (report, tx) = open_cached(&p, &st, &job, &root).expect("a hit");
        let live_dump = heap_core::HeapDump::open(&p).unwrap();
        assert_eq!(report, serde_json::to_value(live_dump.report(25)).unwrap());
        assert!(st.dump.lock().unwrap().is_none());
        let f = run(findings_now(&st)).unwrap();
        assert_eq!(f, serde_json::to_value(live_dump.findings()).unwrap());
        install_live(&st, &job, live_dump, None, tx);
        assert!(st.dump.lock().unwrap().is_some());
        assert!(st.summary.lock().unwrap().is_none());
        assert!(run(live(&st)).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reopen_with_saved_state_is_complete_at_once() {
        use heap_core::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let a = b.prim_array(8, 64);
        b.root(0x01, a);
        let root = std::env::temp_dir().join(format!("state-hit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let p = root.join("app.hprof");
        std::fs::write(&p, b.bytes()).unwrap();
        let d = heap_core::HeapDump::open(&p).unwrap();
        d.build_retention(&|_, _, _| {}).unwrap();
        let st = AppState::default();
        write_cache(&d, &test_card(), &p, &root, cache_settings(&st, &root)).unwrap();
        let job = st.begin_job();
        assert!(open_cached(&p, &st, &job, &root).is_some());
        let full = open_state_for(&p, &st, &root).expect("the saved state loads");
        assert!(full.retention_ready());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reopen_without_saved_state_falls_back() {
        // A cache from before the whole analysis was saved: summary and stamp only.
        let (root, p) = cached_dump("nostate");
        std::fs::remove_dir_all(root.join("app.hprof.heapai").join("state")).unwrap();
        let st = AppState::default();
        let job = st.begin_job();
        assert!(open_cached(&p, &st, &job, &root).is_some());
        assert!(open_state_for(&p, &st, &root).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn app_packages_answers_before_and_after_the_swap() {
        let (root, p) = cached_dump("pkgs");
        let st = Arc::new(AppState::default());
        let job = st.begin_job();
        let (_, tx) = open_cached(&p, &st, &job, &root).expect("a hit");
        let ask = |st: &Arc<AppState>| {
            let (done, got) = std::sync::mpsc::channel();
            let st = st.clone();
            std::thread::spawn(move || done.send(run(app_packages_now(&st)).is_ok()));
            got.recv_timeout(std::time::Duration::from_secs(10))
                .expect("app_packages hung: it holds the dump lock while locking it again")
        };
        assert!(ask(&st), "served from the summary");
        install_live(&st, &job, heap_core::HeapDump::open(&p).unwrap(), None, tx);
        assert!(ask(&st), "served from the live dump");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn newer_open_discards_background_result() {
        let (root, p) = cached_dump("newer");
        let st = AppState::default();
        let job = st.begin_job();
        let (_, tx) = open_cached(&p, &st, &job, &root).expect("a hit");
        let _newer = st.begin_job();
        install_live(&st, &job, heap_core::HeapDump::open(&p).unwrap(), None, tx);
        assert!(
            st.dump.lock().unwrap().is_none(),
            "a stale job never installs its dump"
        );
        assert_eq!(
            run(live(&st)).err().as_deref(),
            Some("No heap dump is open.")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_during_background_load_never_brings_the_session_back() {
        let (root, p) = cached_dump("del-bg");
        let st = AppState::default();
        let job = st.begin_job();
        let (_, tx) = open_cached(&p, &st, &job, &root).expect("a hit");
        forget_session(&st);
        install_live(&st, &job, heap_core::HeapDump::open(&p).unwrap(), None, tx);
        assert!(st.dump.lock().unwrap().is_none());
        assert!(st.summary.lock().unwrap().is_none());
        assert!(run(live(&st)).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cache_write_after_delete_is_dropped() {
        use heap_core::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let root = std::env::temp_dir().join(format!("late-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let p = root.join("app.hprof");
        std::fs::write(&p, b.bytes()).unwrap();
        let d = heap_core::HeapDump::open(&p).unwrap();
        let st = AppState::default();
        let job = st.begin_job();
        forget_session(&st);
        write_cache_if_current(
            &st,
            &job,
            &d,
            &test_card(),
            &p,
            &root,
            serde_json::Value::Null,
        )
        .unwrap();
        assert!(!root.join("app.hprof.heapai").join("stamp.json").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cancelling_a_source_add_leaves_the_heap_load_running() {
        let st = AppState::default();
        let job = st.begin_job();
        let clone = Arc::new(AtomicBool::new(false));
        *st.clone_job.lock().unwrap() = Some(clone.clone());
        cancel_flag(&st.clone_job);
        assert!(clone.load(Ordering::Relaxed));
        assert!(!job.load(Ordering::Relaxed));
        cancel_flag(&st.job);
        assert!(job.load(Ordering::Relaxed));
    }

    #[test]
    fn a_reopen_at_startup_waits_for_saved_sources_before_keying_the_cache() {
        let (root, p) = cached_dump("startup");
        // Written while sources were connected (the full open finished after the startup restore).
        let with = AppState::default();
        *with.sources.lock().unwrap() =
            Some(Arc::new(source_set(&["src/main/java/com/acme/A.java"])));
        let d = heap_core::HeapDump::open(&p).unwrap();
        write_cache(&d, &test_card(), &p, &root, cache_settings(&with, &root)).unwrap();
        // Reopened at startup: the restore is still running when the open starts.
        let st = Arc::new(AppState::default());
        st.begin_restore();
        let job = st.begin_job();
        let bg = st.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            *bg.sources.lock().unwrap() =
                Some(Arc::new(source_set(&["src/main/java/com/acme/A.java"])));
            bg.end_restore();
        });
        assert!(open_cached(&p, &st, &job, &root).is_some());
        t.join().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn retention_phases_share_one_scale() {
        use heap_core::retention::Phase::*;
        let order = [Edges, Dfs, Predecessors, Dominators, Sizes];
        let mut last = 0;
        for ph in order {
            for (d, t) in [(0, 10), (5, 10), (10, 10)] {
                let p = retention_permille(ph, d, t);
                assert!(p >= last, "{ph:?} {d}/{t} went back to {p} from {last}");
                last = p;
            }
        }
        assert_eq!(last, 1000);
    }

    #[test]
    fn background_progress_never_goes_back() {
        let r = Rising::default();
        assert_eq!(r.next(40), 40);
        assert_eq!(r.next(97), 97);
        assert_eq!(
            r.next(53),
            97,
            "a phase that restarts its count does not move the bar back"
        );
        assert_eq!(r.next(99), 99);
    }

    #[test]
    fn a_miss_or_a_mask_change_is_not_a_hit() {
        let (root, p) = cached_dump("miss");
        let st = AppState::default();
        let job = st.begin_job();
        let mut s = load_settings(&root);
        s.mask_all = !s.mask_all;
        privacy::settings::save(&root, &s).unwrap();
        assert!(open_cached(&p, &st, &job, &root).is_none());
        assert!(st.summary.lock().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_analysis_removes_sidecar() {
        let (root, p) = cached_dump("delete");
        assert!(root.join("app.hprof.heapai").exists());
        remove_cache(&p, &root).unwrap();
        assert!(!root.join("app.hprof.heapai").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn background_progress_runs_once_from_0_to_100() {
        assert_eq!(background_pct("checking", 0, 10), 0);
        assert!(background_pct("reading", 10, 10) <= background_pct("indexing", 0, 10));
        assert!(background_pct("indexing", 10, 10) <= background_pct("retention", 0, 10));
        assert_eq!(background_pct("detectors", 1, 1), 100);
    }

    fn source_set(files: &[&str]) -> SourceSet {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("pkgs-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for f in files {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            let pkg = f
                .trim_start_matches("src/main/java/")
                .rsplit_once('/')
                .map(|(d, _)| d.replace('/', "."));
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            let head = pkg
                .map(|p| {
                    format!(
                        "package {p};
"
                    )
                })
                .unwrap_or_default();
            std::fs::write(
                &p,
                format!(
                    "{head}public class {name} {{}}
"
                ),
            )
            .unwrap();
        }
        let ix = SourceIndex::build(&root.to_string_lossy()).unwrap();
        let spec = heap_ingest::sources::SourceSpec::Folder {
            path: root.to_string_lossy().into_owned(),
        };
        let src = Source {
            id: "s".into(),
            spec,
            dir: root.clone(),
            label: "s".into(),
            skipped: 0,
        };
        SourceSet {
            items: vec![(src, Arc::new(ix))],
        }
    }

    #[test]
    fn coverage_says_where_each_class_is_or_why_it_is_not() {
        let set = source_set(&[
            "src/main/java/com/acme/A.java",
            "src/main/java/other/B.java",
        ]);
        let rows = set.coverage(&[
            "com.acme.A".into(),
            "com.acme.B".into(),
            "com.acme.C".into(),
        ]);
        assert_eq!(
            rows[0].path.as_deref(),
            Some("src/main/java/com/acme/A.java")
        );
        assert!(
            rows[1]
                .reason
                .as_deref()
                .unwrap()
                .starts_with("src/main/java/other/B.java is in your source folder")
        );
        assert_eq!(
            rows[2].reason.as_deref(),
            Some("No file named C.java in your source folders.")
        );
    }

    #[test]
    fn source_packages_skip_the_default_package() {
        let set = source_set(&["src/main/java/com/acme/A.java", "src/main/java/B.java"]);
        assert_eq!(set.packages().into_iter().collect::<Vec<_>>(), ["com.acme"]);
        let only_default = source_set(&["src/main/java/B.java"]);
        assert!(only_default.packages().is_empty());
        assert_eq!(
            effective_packages(&[], Some(&only_default)),
            (None, "guessed")
        );
    }

    #[test]
    fn many_source_packages_collapse_to_their_common_prefix() {
        let set = source_set(&[
            "src/main/java/com/acme/shop/orders/A.java",
            "src/main/java/com/acme/shop/orders/api/B.java",
            "src/main/java/com/acme/shop/billing/C.java",
            "src/main/java/com/acme/shop/D.java",
        ]);
        assert_eq!(
            effective_packages(&[], Some(&set)),
            (Some(vec!["com.acme.shop".into()]), "sources")
        );
    }

    #[test]
    fn effective_packages_precedence() {
        let set = source_set(&[
            "src/main/java/com/acme/A.java",
            "src/main/java/org/acme/B.java",
        ]);
        let mine = vec!["net.mine".to_string()];
        assert_eq!(
            effective_packages(&mine, Some(&set)),
            (Some(mine.clone()), "setting")
        );
        assert_eq!(
            effective_packages(&[], Some(&set)),
            (Some(vec!["com.acme".into(), "org.acme".into()]), "sources")
        );
        assert_eq!(effective_packages(&[], None), (None, "guessed"));
    }
    use heap_ingest::IngestStage::*;

    #[test]
    fn progress_maps_every_ingest_stage() {
        for (s, name) in [
            (Checking, "checking"),
            (Extracting, "extracting"),
            (Hashing, "hashing"),
            (Reading, "reading"),
            (Indexing, "indexing"),
            (Threads, "threads"),
            (Sizes, "sizes"),
        ] {
            let p = Progress::stage(s, 3, 7);
            assert_eq!((p.stage, p.done, p.total), (name, 3, 7));
            assert!(p.early_signal.is_none());
        }
    }

    #[test]
    fn newer_job_cancels_and_supersedes_older() {
        let st = AppState::default();
        let (j1, j2) = (st.begin_job(), AppState::begin_job(&st));
        assert!(j1.load(Ordering::Relaxed));
        assert!(!j2.load(Ordering::Relaxed));
        assert!(!st.is_current(&j1));
        assert!(st.is_current(&j2));
    }

    #[test]
    fn ingest_error_serialises_kind_title_guidance() {
        let e = IngestError {
            kind: heap_ingest::ErrorKind::NotHprof,
            title: "t".into(),
            guidance: "g".into(),
        };
        let v: serde_json::Value = serde_json::from_str(&error_json(&e)).unwrap();
        assert_eq!(v["kind"], "not_hprof");
        assert_eq!(
            (v["title"].as_str(), v["guidance"].as_str()),
            (Some("t"), Some("g"))
        );
    }

    #[test]
    fn reveal_target_names_object_and_field() {
        assert_eq!(
            reveal_target(0x7f01c0, Some("password")),
            "0x7f01c0.password"
        );
        assert_eq!(reveal_target(255, None), "0xff");
    }

    #[test]
    fn workspace_is_cached_and_not_stale() {
        let dir = std::env::temp_dir().join(format!("tauri_ws_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.hprof");
        std::fs::write(&f, b"x").unwrap();
        // SAFETY: only this test touches HEAPAI_DATA_DIR in this crate.
        unsafe { std::env::set_var("HEAPAI_DATA_DIR", dir.join("data")) };
        let (cache, open) = (Mutex::new(None), Mutex::new(Some(f.clone())));
        let w = cached_workspace(&cache, &open, &f).unwrap();
        assert_eq!(cache.lock().unwrap().as_ref().unwrap().key, w.key);
        *cache.lock().unwrap() = None;
        *open.lock().unwrap() = None;
        cached_workspace(&cache, &open, &f).unwrap();
        assert!(cache.lock().unwrap().is_none());

        // Same env var: a list change keeps saved sources that are not loaded; replace drops them.
        let root = dir.join("data");
        let none = AtomicBool::new(false);
        let mut saved = vec![];
        for n in ["s1", "s2"] {
            std::fs::create_dir_all(dir.join(n)).unwrap();
            std::fs::write(dir.join(n).join("A.java"), "class A {}").unwrap();
            let spec = SourceSpec::Folder {
                path: dir.join(n).to_string_lossy().into(),
            };
            saved.push(ingest_sources::add(&root, spec, None, &none, &|_, _| {}).unwrap());
        }
        ingest_sources::save(&root, &saved).unwrap();
        let st = AppState::default();
        let ix = Arc::new(SourceIndex::build(&saved[0].dir.to_string_lossy()).unwrap());
        *st.sources.lock().unwrap() = Some(Arc::new(SourceSet {
            items: vec![(saved[0].clone(), ix)],
        }));
        mutate(&st, false, |_| {});
        assert_eq!(ingest_sources::load(&root).len(), 2);
        mutate(&st, true, |items| items.clear());
        assert!(ingest_sources::load(&root).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn export_target_names_format_and_preset() {
        assert_eq!(
            export_target(Format::Jira, Preset::CustomerSafe),
            "jira/customer_safe"
        );
    }

    #[test]
    fn failed_audit_writes_nothing() {
        let wrote = std::cell::Cell::new(false);
        let r = audited_write(
            || Err("disk full".into()),
            || {
                wrote.set(true);
                Ok(())
            },
        );
        assert!(r.unwrap_err().contains("nothing was saved"));
        assert!(!wrote.get());
        assert!(audited_write(|| Ok(()), || Ok(())).is_ok());
    }
}
