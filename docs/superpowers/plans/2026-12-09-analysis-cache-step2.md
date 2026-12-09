# Analysis cache step 2 — whole engine state Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Reopening an unchanged dump gives the full, live `HeapDump` (every view, complete data) in seconds, with no background re-index.

**Architecture:** After the first full open, the engine writes its state into the dump's sidecar folder. Big arrays (objects, dominator arrays, retained sizes) go in one raw file each, and the small tables go in one gzipped JSON file. A manifest records every array's element size and length. On reopen with a valid stamp, the arrays are memory-mapped copy-on-write: no read and no RAM until a page is touched. The tables are parsed, and the retention `OnceLock`s are filled, so `HeapDump` is complete at once. Any problem with the state falls back to step 1 (summary plus background re-index), which then writes the state.

**Tech Stack:** Rust (heap-core, heap-ingest, desktop src-tauri), memmap2 (already a dependency), serde/serde_json/flate2 (already in the tree).

**Spec:** `docs/superpowers/specs/2026-12-08-analysis-cache-design.md` (section "Step 2: whole engine state").

## Global Constraints

- Cache files are untrusted input: check every length against the file size before mapping, and never panic on a bad file. A bad file means "no state" and the open falls back.
- The cache never makes the first open fail. A failed or partial state write leaves no state behind (the manifest is written last) and the summary cache still works.
- No new crates. `cargo deny check licenses` must still pass.
- `cargo fmt --all --check` is clean, and there are no company names or real data in tests.
- Never commit `*.hprof` files.

## Review Focus

- A state from a different size model or app packages is never used: the stamp already covers the settings, and the manifest repeats the size model.
- A truncated or zero-length array file (disk filled mid-write) loads as "no state". It must not fault on a mapped page.
- Windows cannot delete a mapped file: "Delete analysis" while the state is mapped must drop the live dump first.
- An old sidecar (step 1 only, with no state) still reopens instantly, and the state gets written after the background load.
- The disk is full while writing the state: the open still succeeds and no partial state is left.

---

### Task 1: Read-only mapped arrays

**Files:** Modify `crates/heap-core/src/retention/scratch.rs`, `crates/heap-core/src/index.rs` (`ObjEntry` gets `#[repr(C)]` and `Elem`).

**Produces:** `MmapVec::<T>::open(path: &Path, len: usize) -> Result<MmapVec<T>>`, a copy-on-write map that fails unless the file is exactly `len * size_of::<T>()` bytes. `Elem` is implemented for `ObjEntry`. `MmapVec::<T>::write_to(&self, path: &Path) -> io::Result<()>`.

- [ ] Test `opened_array_reads_back_and_rejects_wrong_size`: write 1000 u64s, open them with len 1000 and compare, then expect len 1001 and a 7-byte file to fail. A write to the opened map leaves the file unchanged.
- [ ] Implement it with `MmapOptions::map_copy`.

### Task 2: `Index::objects` can be mapped

**Files:** Modify `crates/heap-core/src/index.rs` and every `index.objects` use that needs `Vec` (push/sort during build).

**Produces:** `pub enum Objects { Owned(Vec<ObjEntry>), Mapped(MmapVec<ObjEntry>) }` with `Deref<Target = [ObjEntry]>`. The build still fills a `Vec`.

- [ ] The existing heap-core suite stays green, with no behaviour change.

### Task 3: Save and load the engine state

**Files:** Create `crates/heap-core/src/state.rs`. Modify `lib.rs` (constructor from parts) and `retention/dominators.rs` (`pre`, `idom` and `retained` become `MmapVec`, filled the same way).

**Produces:**
- `HeapDump::save_state(&self, dir: &Path) -> Result<()>` writes `state/objects.bin`, `pre.bin`, `idom.bin`, `vertex.bin`, `pred_off.bin`, `pred.bin`, `retained.bin`, `dom_off.bin`, `dom_child.bin`, `tables.json.gz` (strings, classes, frames, traces, roots, thread roots, frame roots, class rows, dangling, reachable bytes, size model, flags, warnings, damage), and `manifest.json` last (format version, size model, per-array element size and length).
- `HeapDump::open_state(dump: &Path, dir: &Path) -> Result<Option<HeapDump>>` returns `None` for a missing, partial or invalid state.

- [ ] Test `state_round_trip_gives_the_same_answers`, on the test dump:
  - Open it, build retention, save the state, then open from the state.
  - Compare `summary()`, the histogram, the root dominator page, a child page, the retained sizes of ten ids, the retention paths of one object, and the finding titles.
- [ ] Test `damaged_state_is_ignored`: a truncated `retained.bin`, a deleted `manifest.json`, a manifest with the wrong version, and garbage in `tables.json.gz` each return `Ok(None)`.
- [ ] Test `state_is_not_written_without_retention`: `save_state` before retention is built returns an error and writes no manifest.

### Task 4: Desktop uses the state

**Files:** Modify `apps/desktop/src-tauri/src/cache.rs` and `lib.rs`.

- When saving after `prepare`, also call `save_state(dir)` on the background thread. On error, remove `state/` and keep the summary.
- On reopen with a valid stamp, try `open_state` first:
  - On success, install the live dump at once. There's no background job, and progress reports done.
  - If it returns `None`, fall back to the step 1 path, which saves the state when its background load finishes.
- Before "Delete analysis" removes the sidecar, drop the live dump.

- [ ] Test `reopen_with_state_is_live_at_once`: on a test dump, after the first open and save, the second open has `summary_only == None` and no background job.
- [ ] Test `reopen_without_state_falls_back_and_then_writes_it`.

### Task 5: Measure on the real dump

- [ ] Build and install the app, open the 3.6 GB dump fresh, and record the time taken and the size of `state/`.
- [ ] Reopen it and record the time to a complete heap. Check that dominator expand, the inspector, retention paths, search and export answer at once.
- [ ] Update the "Fast reopen" text in `README.md` and the user guide with the measured numbers.
