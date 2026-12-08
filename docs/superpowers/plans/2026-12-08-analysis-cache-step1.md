# Analysis cache, step 1 (summary) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Reopening an unchanged dump shows the incident story in seconds, from a small summary saved in a `<dump>.heapai/` folder next to the dump. The full heap loads in the background.

**Architecture:** `heap-ingest` gains a `sidecar` module that knows where the cache folder lives, stamps a dump (size, mtime, head and tail hash, settings) and reads and writes the stamp and `summary.json.gz` atomically. The desktop app gains `cache.rs`, which builds a `Summary` (the JSON the cacheable commands return) from a live dump. `open_dump` checks the sidecar first: on a hit it serves the summary and opens the dump in the background; on a miss it opens as today and writes the summary afterwards.

**Tech Stack:** Rust 2024, `serde_json`, `flate2` (already in the workspace), `sha2`, `tokio::sync::watch` (tokio's `sync` feature is already on in `apps/desktop/src-tauri`), React/TS for the status bar.

**Spec:** `docs/superpowers/specs/2026-12-08-analysis-cache-design.md`. Step 2 (whole engine state) gets its own plan.

## Global Constraints

- Cache folder: `<dump file name>.heapai/` in the dump's folder. If that can't be written: `<data dir>/workspaces/<key>/heapai/` (the dump's existing workspace).
- For `.gz` and `.zip` inputs the folder sits next to the archive, and the stamp describes the archive.
- Files: `stamp.json`, `summary.json.gz`. Each is written to a temp name in the same folder, then renamed; `stamp.json` is written last.
- Valid only if all match: format version, size in bytes, modified time, SHA-256 of the first 1 MiB and of the last 1 MiB, and the result-changing settings. Store the full-file SHA when it's known.
- Result-changing settings: the size model, the effective app packages, and `mask_all`. `mask_all` is included because thread stacks carry displayed values.
- Any mismatch, missing file or unreadable file is a silent miss (log the reason, analyse fresh, rewrite).
- Writing the cache never delays the first screen and never fails the open.
- The cache is untrusted input: decompress at most 256 MiB and treat a JSON error as a miss. Never render it as HTML (the existing UI already escapes).
- "Delete analysis" removes the cache folder too.
- After a hit, the background full open starts at once (user decision 2026-12-08). Cancel and opening another dump stop it.
- No new Rust dependencies.

## Review Focus

- The dump is replaced by a different file of the same size with the original mtime (a copy tool keeps it). Expect a miss: the head/tail hash catches it. Test in Task 1.
- The dump's folder is read-only, or a *file* named `<dump>.heapai` already exists. Expect the workspace fallback, and the open still succeeds. Test in Task 1.
- The app crashes halfway through writing the cache. Expect the next open to miss, never to serve half a summary: the stamp is written last and a temp file is never read. Test in Task 1.
- The user turns on "mask all values" after the cache was written. Expect a miss, so unmasked values are never shown. Test in Task 3.
- The user opens another dump while the background full open of the first is still running. Expect the old job to stop and its result to be discarded, never swapped into the new session. Test in Task 4.

---

### Task 1: `sidecar` module in heap-ingest

**Files:**
- Create: `crates/heap-ingest/src/sidecar.rs`
- Modify: `crates/heap-ingest/src/lib.rs` (add `pub mod sidecar;`)
- Test: `crates/heap-ingest/tests/sidecar.rs`

**Interfaces:**
- Produces:
  - `pub const FORMAT_VERSION: u32 = 1;`
  - `#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] pub struct Stamp { pub version: u32, pub size: u64, pub mtime_ns: u128, pub head_sha: String, pub tail_sha: String, pub full_sha: Option<String>, pub settings: serde_json::Value }`
  - `pub fn stamp_of(dump: &Path, settings: serde_json::Value) -> std::io::Result<Stamp>`: head is `min(size, 1 MiB)` bytes, tail is the last `min(size, 1 MiB)`, both hex SHA-256.
  - `pub fn dir_for(dump: &Path, workspace_dir: &Path) -> PathBuf`: next to the dump if `create_dir_all` there succeeds and a probe write succeeds; else `workspace_dir.join("heapai")`.
  - `pub fn read(dir: &Path, want: &Stamp) -> Option<serde_json::Value>`: `None` unless `stamp.json` parses and equals `want`, ignoring `full_sha` (a stored `Some` matches a wanted `None`), and `summary.json.gz` decompresses within 256 MiB to valid JSON.
  - `pub fn write(dir: &Path, stamp: &Stamp, summary: &serde_json::Value) -> std::io::Result<()>`: removes the old `stamp.json` first, writes `summary.json.gz` through `reuse::write_atomic`, then `stamp.json`.
  - `pub fn remove(dump: &Path, workspace_dir: &Path) -> std::io::Result<()>`: removes both possible folders; a missing folder is fine.

- [ ] **Step 1: Write the failing tests** in `tests/sidecar.rs`, each on a temp dump of 3 MiB of patterned bytes:
  - `round_trip_hits`: `write` then `read` with the same stamp returns the same JSON.
  - `same_size_same_mtime_different_tail_misses`: rewrite the last byte, reset the mtime with `File::set_modified` to the original, re-stamp; `read` returns `None`.
  - `size_or_settings_change_misses`: an appended byte gives `None`; settings `{"mask_all":true}` against a stored `false` gives `None`.
  - `half_written_cache_misses`: `write`, then delete `stamp.json`, gives `None`. Truncating `summary.json.gz` to 10 bytes gives `None`. A leftover `*.tmp*` file next to them is ignored.
  - `blocked_folder_falls_back_to_workspace`: create a *file* named `<dump>.heapai`; `dir_for` returns `<ws>/heapai`, and `write`/`read` work there.
  - `oversized_summary_misses`: a hand-written gz that inflates past 256 MiB (zeros) gives `None`.
  - `remove_clears_both`: after `remove`, both folders are gone and calling it again is `Ok`.

- [ ] **Step 2: Run them to see them fail**

  Run: `cargo test -p heap-ingest --test sidecar`. Expected: compile error, `sidecar` not found.

- [ ] **Step 3: Implement `sidecar.rs`** with the interfaces above. Use `flate2::read::GzDecoder` + `Read::take(256 << 20 + 1)` for the cap; read `mtime` via `metadata().modified()` as nanoseconds since `UNIX_EPOCH`.

- [ ] **Step 4: Run the tests to see them pass**

  Run: `cargo test -p heap-ingest --test sidecar`. Expected: 7 passed.

- [ ] **Step 5: Commit** `feat(ingest): sidecar cache folder, stamp and summary file`

### Task 2: `Summary` built from a live dump

**Files:**
- Create: `apps/desktop/src-tauri/src/cache.rs`
- Modify: `apps/desktop/src-tauri/src/lib.rs` (`mod cache;`)
- Modify: `crates/heap-core/src/lib.rs`: add `pub fn size_model(&self) -> SizeModel` only if no public getter exists.

**Interfaces:**
- Consumes: `HeapDump::{report, findings, thread_overview, threads, thread_stack, histogram, dominator_children, app_packages_in_use}`, `DumpCard`.
- Produces:
  - `#[derive(Serialize, Deserialize, Clone)] pub struct Summary { pub report: Value, pub card: Value, pub findings: Value, pub thread_overview: Value, pub threads: Value, pub stacks: BTreeMap<u32, Value>, pub histogram: Value, pub dominators_root: Value, pub app_packages: Vec<String> }`
  - `pub fn build(dump: &HeapDump, card: &DumpCard) -> Summary`. `report` is `dump.report(25)`, as `open_dump` uses. `stacks` covers every thread, capped at 5,000 threads. `histogram` is the full `dump.histogram()`. `dominators_root` is `dominator_children(None, 0, 100)`.
  - `pub fn settings(dump: &HeapDump, mask_all: bool) -> Value`, producing `{"size_model": "<Debug of size model>", "app_packages": [...], "mask_all": bool}`.
  - `pub fn histogram_from(s: &Summary, filter: Option<&str>, top: Option<usize>) -> Value`, with the same filter, `500` default and `5000` cap as the `histogram` command.
  - `pub fn dominators_from(s: &Summary, offset: usize, limit: usize) -> Option<Value>`: `Some` only when `offset + limit <= 100` or the rows cover `total`. The rows are sliced; `total` is unchanged.

- [ ] **Step 1: Write failing tests** in `cache.rs`'s `#[cfg(test)]` module on a `DumpBuilder` dump with a crash thread and a large retained array (as in `crates/heapai/src/report.rs` tests):
  - `summary_matches_live_answers`: for each field, `summary.findings == serde_json::to_value(dump.findings())`, and likewise for `thread_overview`, `report`, and `stacks[&serial] == to_value(dump.thread_stack(serial).unwrap())`.
  - `json_round_trip`: `serde_json::from_value::<Summary>(to_value(&s))` equals `s` (compare as `Value`).
  - `histogram_and_dominator_slices`: `histogram_from(&s, Some("byte"), Some(1))` has 1 row whose class contains `byte`. `dominators_from(&s, 0, 10)` is `Some` with `rows.len() <= 10`, and `dominators_from(&s, 95, 10)` is `None` when `total > 105`.
  - `settings_change_with_mask`: `settings(&d, true) != settings(&d, false)`.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test -p heap-analyzer-ai cache::`. Expected: compile error.

- [ ] **Step 3: Implement `cache.rs`** with the interfaces above.

- [ ] **Step 4: Run them to see them pass.** Same command. Expected: 4 passed.

- [ ] **Step 5: Commit** `feat(desktop): summary of what the screens show, built from a live dump`

### Task 3: Write the cache after a full open

**Files:**
- Modify: `apps/desktop/src-tauri/src/lib.rs`: in `open_dump`, after the dump is installed in `state` and `apply_app_packages` has run.

**Interfaces:**
- Consumes: `sidecar::{stamp_of, dir_for, write}`, `cache::{build, settings}`, `load_settings(..).mask_all`.
- Produces: `fn save_cache(dump: Arc<HeapDump>, card: DumpCard, path: PathBuf, ws_dir: PathBuf, mask_all: bool)` spawns a `std::thread` that builds and writes the cache, logs any error with `eprintln!` and never returns it. `path` is the file the user opened (the archive for `.gz`/`.zip`).

- [ ] **Step 1: Write the failing test** `full_open_writes_cache_and_mask_change_misses` in the existing `lib.rs` test module. Write a `DumpBuilder` dump to a temp folder and call the factored `save_cache` body (`fn write_cache(...) -> io::Result<()>`, which `save_cache` runs on its thread).
  - Assert that `<dump>.heapai/stamp.json` exists.
  - Assert that `sidecar::read(dir, &stamp_of(p, settings(&d, false)))` is `Some`.
  - Assert that `sidecar::read(dir, &stamp_of(p, settings(&d, true)))` is `None`.

- [ ] **Step 2: Run it to see it fail.** Expected: `write_cache` not found.

- [ ] **Step 3: Implement `write_cache` and `save_cache`, and call `save_cache` from `open_dump` on the miss path.** Pass `full_sha` from the workspace key when it's already known; otherwise pass `None`.

- [ ] **Step 4: Run it to see it pass.**

- [ ] **Step 5: Commit** `feat(desktop): save the analysis summary next to the dump after opening`

### Task 4: Serve a hit, open the full heap in the background

**Files:**
- Modify: `apps/desktop/src-tauri/src/lib.rs`: `AppState`, `open_dump`, `current`, the commands below, `delete_analysis`
- Modify: `apps/desktop/src/shell/StatusBar.tsx`, `apps/desktop/src/ipc/types.ts` (the `Progress` stage union)
- Test: `apps/desktop/src-tauri/src/lib.rs` tests, `apps/desktop/src/shell/StatusBar.test.tsx` (create)

**Interfaces:**
- Consumes: Tasks 1–3.
- Produces:
  - `AppState` gains `summary: Mutex<Option<Arc<cache::Summary>>>` and `live: Mutex<tokio::sync::watch::Receiver<Option<Arc<HeapDump>>>>` (default: a closed channel holding `None`).
  - `async fn live(state: &AppState) -> Cmd<Arc<HeapDump>>` returns `state.dump` if it's set. Otherwise it awaits the watch receiver until `Some`. If the job is cancelled or replaced, it returns `"No heap dump is open."`. Every command that today calls `current(&state)?` and isn't listed below switches to `live(&state).await?`.
  - The cacheable commands use the summary when `state.dump` is `None` and `state.summary` is `Some`. These are `findings`, `thread_overview`, `threads`, `thread_stack`, `thread_stacks`, `histogram` (via `histogram_from`), `dominators` with `parent: None` (via `dominators_from`, else `live`), `dump_card`, and `app_packages`. Their return types become `Cmd<serde_json::Value>`; live answers go through `serde_json::to_value`, so the frontend sees the same JSON.
  - New progress stage `"background"`: `Progress::named("background", done, total)` with the indexing percentage. The final `"done"` is sent when the live dump is installed.

- [ ] **Step 1: Write the failing Rust tests:**
  - `hit_serves_summary_then_swaps_in_live`: write a cache for a test dump (Task 3's `write_cache`). Run the hit path (factor `open_cached(path, state) -> Option<Report>` out of `open_dump`). Assert:
    - it returns `Some(report)` equal to the cached `report`;
    - `findings` answers from the summary while `state.dump` is `None`;
    - after the background job finishes, `state.dump.is_some()` and `live` returns it.
  - `newer_open_discards_background_result`: start a hit for dump A. Call `begin_job` (as opening dump B does) before A's background open finishes. Assert A's dump is never installed and `live` for the old receiver returns the error.
  - `delete_analysis_removes_sidecar`: after `delete_analysis`, `<dump>.heapai` does not exist.

- [ ] **Step 2: Write the failing TS test** `StatusBar.test.tsx`: given a progress event `{stage: "background", done: 40, total: 100}`, the status bar shows `Loading the full heap in the background… 40%`. After `{stage: "done"}`, that text is gone.

- [ ] **Step 3: Run both test sets to see them fail.** Run `cargo test -p heap-analyzer-ai hit_serves newer_open delete_analysis_removes` and `pnpm vitest run src/shell/StatusBar.test.tsx`.

- [ ] **Step 4: Implement.** On a hit, `open_dump`:
  - installs `summary`, `card`, `dump_path` and `ws` under the job lock, as the miss path does;
  - returns the cached report;
  - spawns the existing open plus `prepare` with the same job flag, sending `"background"` progress;
  - when that finishes, still current: sets `state.dump`, clears `state.summary` and sends on the watch. If not current, it drops the dump.

  `delete_analysis` calls `sidecar::remove`. In `docs/ARCHITECTURE.md`, next to the `reuse.rs` row, add a `sidecar.rs` row. It says the cache sits next to the dump, so auto-purge does not reach it and only "Delete analysis" removes it.

- [ ] **Step 5: Run the tests to see them pass**, then `cargo test --workspace` and `pnpm vitest run`. Expected: all green.

- [ ] **Step 6: Manual check on the 1.18 GB synthetic dump** (`D:\Projects\Dumps\synth\n25m.hprof`). Run `pnpm tauri dev`, open the dump and close the app. Reopen the dump: the story shows within 5 s and the status bar shows background progress. Clicking an object waits, then answers.

- [ ] **Step 7: Commit** `feat(desktop): reopen from the cached summary, load the full heap in the background`
