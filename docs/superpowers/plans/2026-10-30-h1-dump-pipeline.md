# H1 Dump Pipeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Open `.hprof`, `.hprof.gz`, `.zip` and `.tar.gz` dumps safely, with validation, RAM pre-check, damaged-input explanations, SHA-256 workspace reuse, real progress stages and cancel.

**Architecture:**
- heap-core gains the additive `OpenOptions` contract (progress and cancel), plus JFR/Android detection, an object estimate and a system-properties reader.
- The new crate `crates/heap-ingest` does sniffing, extraction with bomb limits, hashing, the RAM check, the dump card and workspace reuse, on top of D's `privacy::workspace`.
- The Tauri `open_dump` drives it over the existing `Channel<Progress>`. The CLI uses it for archives.

**Tech Stack:** Rust 2024, flate2 (miniz_oxide), zip (deflate only), tar, sha2, sysinfo, Tauri 2, React/TS, vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-10-30-h-ingestion-design.md` (§2–5, §7–10). H2 (sources, spec §6) gets its own plan after H1.

## Global Constraints

- Every new Rust dependency passes `cargo deny check` (`deny.toml` allow-list) before code uses it. `zip` is built with `default-features = false, features = ["deflate"]`, and `flate2` with its default miniz_oxide backend.
- Bounds-checked reads; malformed input returns an error, never a panic. No `unwrap()` on input-derived values.
- `HeapDump::open(path)` keeps its signature and behaviour; every existing test passes unchanged.
- Shared files (`crates/heap-core/src/lib.rs`, `src-tauri/src/lib.rs` handler list, `ipc/api.ts`, `ipc/types.ts`, `dev/mockIpc.ts`): **append only**, never reorder or reformat others' code.
- Limits (spec §4.1):
  - free disk ≥ estimate + 2 GB up front, and stop at free-at-start − 2 GB;
  - ratio ≤ 200×; absolute size ≤ 256 GB;
  - scan ≤ 1,000 entries; exactly one regular file ending `.hprof` (case-insensitive).
- Extracted output name is always `dump.hprof`; entry names are never used as paths.
- RAM: `need = objects × 40 + 300 MiB`; `allow = 0.7 × total physical`; refuse if `need > allow`; soft warning if `need > available`.
- The workspace comes only from `privacy::workspace::root()` and `Workspace::open(root, sha256_hex)` (D). Never next to the dump. The desktop app never calls `for_dump`.
- Heap-derived card text (JVM version, main class) is untrusted: `privacy::redact` before it leaves heap-ingest, `visibleText` in the UI. Never the full `sun.java.command`.
- No network code in H1. No new listening port.
- Never commit `*.hprof` or `testing/dumps/`. Tests build dumps in memory, or in `tempfile`-style dirs under `std::env::temp_dir()` that they delete.

## Review Focus

1. **A second open while the first is still extracting or indexing.** The first job is cancelled, its `.partial-*` dir is removed, and only the second result reaches the UI. Test in Task 7.
2. **A workspace dir that exists but whose `dump.hprof` is missing** (deleted by the user or a purge). Treat it as a miss and re-extract; never fail with "file not found". Test in Task 6.
3. **`index.json` corrupt, unreadable or from an older shape.** Treat it as empty and rewrite it; opening never fails because of the cache. Test in Task 6.
4. **The free-disk query fails** (no matching mount, network drive). Don't refuse up front; the streaming caps (ratio, 256 GB) still apply. Test in Task 4.
5. **Archive entry names that look like dumps in odd ways**: `dir/Heap.HPROF` is accepted; `heap.hprof.gz` inside a zip is refused as nested; `heap.hprof/` (a directory) is ignored. Test in Task 4.

---

### Task 1: `OpenOptions`, progress and cancel in heap-core

**Files:**
- Modify: `crates/heap-core/src/lib.rs` (append `Stage`, `OpenOptions`, `open_with`; `open` delegates)
- Modify: `crates/heap-core/src/error.rs` (append `Cancelled`)
- Modify: `crates/heap-core/src/index.rs` (`build` takes `&OpenOptions`)
- Test: `crates/heap-core/tests/synthetic.rs` (append)

**Interfaces:**
- Produces:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)] #[serde(rename_all = "snake_case")]
  pub enum Stage { Reading, Indexing, Threads, Sizes }
  #[derive(Default, Clone, Copy)]
  pub struct OpenOptions<'a> {
      pub progress: Option<&'a (dyn Fn(Stage, u64, u64) + Sync)>,
      pub cancel: Option<&'a AtomicBool>,
  }
  impl HeapDump { pub fn open_with(path: impl AsRef<Path>, opts: &OpenOptions) -> Result<Self>; }
  // HeapError::Cancelled  -> #[error("the analysis was cancelled")]
  pub(crate) fn index::build(buf: &[u8], header: &Header, opts: &OpenOptions) -> Result<Index>;
  ```

- [ ] **Step 1: Write failing tests** in `synthetic.rs`:
  - `open_with_reports_monotonic_progress_per_stage`: build `build_sample()`, collect `(Stage, done, total)` into a `Mutex<Vec<_>>`. Assert:
    - the stages appear in order `Reading, Indexing, Sizes`;
    - within `Indexing`, `done` is non-decreasing, and the last `done == total == file length`;
    - the dump equals `HeapDump::open` (same `summary().objects`).
  - `open_with_cancel_set_returns_cancelled`: an `AtomicBool` already `true` gives `Err(HeapError::Cancelled)`.
  - `cancel_during_indexing_stops`: a progress callback that sets the flag on the first `Indexing` event gives `Err(Cancelled)`.
- [ ] **Step 2:** Run `cargo test -p heap-core open_with` — expect FAIL (no `open_with`).
- [ ] **Step 3: Implement.**
  - `open` = `open_with(path, &OpenOptions::default())`.
  - `open_with` emits `Reading(0,1)` before mmap, then calls `index::build(.., opts)`, emits `Sizes(0,1)` before `recompute_sizes` and `Sizes(1,1)` after. It checks cancel before each stage.
  - In `build`'s main loop, every 4,096 records: if cancel is set return `Cancelled`; if `pos` advanced ≥ `len/100` since the last report, emit `Indexing(pos, len)`. Emit `Indexing(len, len)` at the end.
  - `Threads` is emitted by heap-ingest (Task 6) around `threads()`, because threads are computed lazily.
- [ ] **Step 4:** `cargo test -p heap-core` — all PASS, including the old tests. Time `cargo test --release -p heap-core --test real_dumps` (if dumps are present) before and after; note the numbers in the commit body. Expect < 2 % difference.
- [ ] **Step 5: Commit** `feat(heap-core): OpenOptions with progress and cancel (roadmap §5 contract)`

### Task 2: JFR and Android detection, object estimate

**Files:**
- Modify: `crates/heap-core/src/format.rs` (`sniff_unsupported`: JFR)
- Modify: `crates/heap-core/src/index.rs` (heap-segment arm; `count_objects` exposure)
- Modify: `crates/heap-core/src/lib.rs` (append `estimate_objects`)
- Test: `crates/heap-core/tests/synthetic.rs` (append)

**Interfaces:**
- Produces:
  - `pub fn estimate_objects(path: impl AsRef<Path>) -> Result<u64>`: mmaps, runs `parse_header`, then `count_objects`.
  - `HeapError::Unsupported(String)` with the text starting `"Android heap dump"` for Android dumps, and `"JFR recording"` for `FLR\0`.

- [ ] **Step 1: Write failing tests:**
  - `jfr_magic_is_named`: bytes `b"FLR\0"` + 60 zeros → `Err(Unsupported(s))` with `s.starts_with("JFR recording")`.
  - `android_sub_record_is_unsupported_not_damage`: `build_sample()` with a heap segment containing sub-record tag `0xFE` → `Err(Unsupported(s))` with `s.starts_with("Android heap dump")` and `s.contains("hprof-conv")`.
  - `other_unknown_sub_record_still_partial`: the existing test `unknown_heap_sub_record_skips_the_segment_and_keeps_the_rest` must still pass, using a non-Android tag.
  - `estimate_matches_index`: `estimate_objects(p)? == open(p)?.summary().objects as u64`.
- [ ] **Step 2:** Run — expect FAIL.
- [ ] **Step 3: Implement.**
  - In the `HEAP_DUMP | HEAP_DUMP_SEGMENT` arm, before the existing damage mapping: `Err(HeapError::UnknownSubRecord { tag, .. }) if ANDROID_TAGS.contains(&tag)` returns `Err(Unsupported(ANDROID_MSG))`.
  - `const ANDROID_TAGS: &[u8] = &[0x89, 0x8A, 0x8B, 0x8C, 0x8D, 0x8E, 0xC3, 0xFE];`
  - Fixed copy:
    - `ANDROID_MSG` = `"Android heap dump — convert it with `hprof-conv in.hprof out.hprof` (Android SDK platform-tools) and open the result; native Android support is planned"`.
    - JFR = `"JFR recording (Java Flight Recorder), not a heap dump — capture one with `jcmd <pid> GC.heap_dump <file>`"`.
- [ ] **Step 4:** `cargo test -p heap-core` — PASS.
- [ ] **Step 5: Commit** `feat(heap-core): explain JFR and Android inputs; estimate_objects`

### Task 3: System-properties hint reader

**Files:**
- Create: `crates/heap-core/src/sysprops.rs`
- Modify: `crates/heap-core/src/lib.rs` (append `pub mod sysprops;`)
- Test: `crates/heap-core/tests/synthetic.rs` (append)

**Interfaces:**
- Consumes: `HeapDump::field`, `HeapDump::string_value`, class statics (`ClassInfo::statics`).
- Produces: `impl HeapDump { pub fn system_properties(&self, keys: &[&str]) -> Vec<(String, String)> }`. It returns only the requested keys that are found, in `keys` order.

- [ ] **Step 1: Write failing tests.** Add a builder `build_sysprops_dump(jdk9: bool)`: class `java.lang.System` with static `props` pointing to a `java.util.Properties`.
  - **JDK 9+ shape:** `Properties.map` → `ConcurrentHashMap.table` → `Node[]`, nodes with `key`, `val` and `next`.
  - **JDK 8 shape:** `Properties` (extends `Hashtable`) `.table` → `Entry[]`, with `key`, `value` and `next`.

  Tests:
  - `reads_java_version_jdk9_and_jdk8`: `system_properties(&["java.version", "sun.java.command"])` returns both pairs for both shapes.
  - `missing_system_class_returns_empty`: `build_sample()` gives `vec![]`.
  - `cyclic_next_chain_terminates`: a node whose `next` points to itself returns within the cap.
- [ ] **Step 2:** Run — FAIL.
- [ ] **Step 3: Implement.**
  - Find `java.lang.System` by name and read its static `props`.
  - Try `map.table` first, then `table`. Walk the buckets and `next` chains, visiting at most 4,096 nodes in total.
  - Read `val` or else `value`; decode keys and values with `string_value`.
  - Any missing link gives an empty result, never an error.
- [ ] **Step 4:** `cargo test -p heap-core sysprops` — PASS.
- [ ] **Step 5: Commit** `feat(heap-core): read selected system properties for the dump card`

### Task 4: heap-ingest crate and archive extraction with bomb limits

**Files:**
- Create: `crates/heap-ingest/Cargo.toml`, `crates/heap-ingest/src/lib.rs`, `crates/heap-ingest/src/archive.rs`, `crates/heap-ingest/src/error.rs`
- Modify: root `Cargo.toml` (append member and workspace deps `heap-ingest`, `flate2`, `zip`, `tar`, `sha2`, `sysinfo`, each with exact latest versions)
- Test: `crates/heap-ingest/tests/archive.rs`

**Interfaces:**
- Produces:
  ```rust
  pub enum ArchiveKind { Gzip, Zip, TarGz }
  pub struct Limits { pub ratio: u64, pub max_bytes: u64, pub max_entries: usize, pub disk_margin: u64 }
  impl Default for Limits { /* 200, 256 GiB, 1000, 2 GiB */ }
  pub struct Extracted { pub path: PathBuf, pub sha256: String, pub bytes: u64, pub compressed: u64 }
  pub fn extract(src: &Path, kind: ArchiveKind, out_dir: &Path, limits: &Limits,
                 free_disk: Option<u64>, progress: &dyn Fn(u64, u64), cancel: &AtomicBool)
                 -> Result<Extracted, IngestError>;   // writes out_dir/dump.hprof
  #[derive(Debug, thiserror::Error, Serialize)]
  pub struct IngestError { pub kind: ErrorKind, pub title: String, pub guidance: String }
  #[derive(Serialize)] #[serde(rename_all = "snake_case")]
  pub enum ErrorKind { Unsupported, NotHprof, TooBig, Disk, Bomb, Archive, Cancelled, Io }
  impl From<heap_core::HeapError> for IngestError;   // Unsupported/NotHprof/Cancelled/Io map to their kinds
  ```
  - `free_disk: None` means unknown: the up-front check is skipped and the streaming caps still apply.
  - `progress(done, total)` is in compressed bytes read.
  - `extract` never deletes `out_dir`; the caller (Task 6) owns the partial dir.

- [ ] **Step 1: Licence gate.** Add the deps, run `cargo deny check` — expect PASS. If it fails, stop and report which crate and licence.
- [ ] **Step 2: Write failing tests** (`tests/archive.rs`; archives built in memory with flate2, zip and tar writers):
  - `gz_round_trip_hash_matches_plain`: sha256 equals `sha2` over the raw bytes; `bytes` equals the input length.
  - `zip_and_targz_single_dump_extract`: entry `dir/Heap.HPROF` is accepted.
  - `ratio_bomb_stops`: 10 MiB of zeros gzipped with `Limits { ratio: 200, .. }` → `ErrorKind::Bomb`, and the title contains `"200×"`.
  - `lying_gzip_isize_does_not_bypass_max_bytes`: `max_bytes = 1 MiB`, 2 MiB payload → `TooBig`.
  - `zip_declared_size_smaller_than_actual_is_caught`: patch the central-directory size → `TooBig` or `Archive`, never a 2 MiB file on disk.
  - `disk_limit_up_front_and_streaming`: `free_disk = Some(3 GiB)` with a zip declaring 2 GiB → `Disk` before any write. `free_disk = Some(2 GiB + 1 MiB)` with a gz of 4 MiB real → `Disk` while streaming.
  - `free_disk_unknown_does_not_refuse` (Review Focus 4).
  - `too_many_entries`: 1,001 empty entries → `Archive`.
  - `two_dumps_or_none_refused`: the guidance names what was found.
  - `nested_archive_refused`: zip containing `heap.hprof.gz` → `Archive`, title contains `"nested"`.
  - `directory_named_hprof_ignored` (Review Focus 5).
  - `encrypted_zip_refused`.
  - `traversal_and_symlink_entry_names_never_used`: a tar with `../../evil.hprof` (the only dump) extracts to `out_dir/dump.hprof` only, with nothing outside `out_dir`. A symlink entry named `x.hprof` is skipped, giving "no dump".
  - `cancel_mid_stream`: a cancel flag set by progress after the first call → `Cancelled`.
- [ ] **Step 3:** Run `cargo test -p heap-ingest` — FAIL.
- [ ] **Step 4: Implement `extract`.**
  - Wrap the decoder in a counting `Write` sink that hashes with `Sha256` and writes through a 1 MiB `BufWriter` to `File::create_new(out_dir/dump.hprof)`.
  - After each chunk, check cancel, `written ≤ ratio × compressed`, `written ≤ max_bytes`, and `written ≤ free_disk − margin`.
  - **zip:** iterate `ZipArchive` by index, scanning at most `max_entries`. Select regular files whose lowercase name ends `.hprof` (directories and `__MACOSX/` skipped). Refuse names ending `.hprof.gz|.zip|.tar|.tgz|.gz` as nested if no other dump is present, and refuse `encrypted()`. Up-front disk check uses `size()`.
  - **tar.gz:** `GzDecoder` → `tar::Archive::entries()`; only `EntryType::Regular` counts.
  - **Up-front estimate:** zip uses the declared size; gz and tar.gz use `15 × compressed`.
- [ ] **Step 5:** `cargo test -p heap-ingest` and `cargo clippy -p heap-ingest -- -D warnings` — PASS.
- [ ] **Step 6: Commit** `feat(heap-ingest): extract gz/zip/tar.gz dumps with bomb, disk and entry limits`

### Task 5: Input sniffing, RAM verdict and dump card

**Files:**
- Create: `crates/heap-ingest/src/precheck.rs`
- Test: `crates/heap-ingest/tests/precheck.rs`

**Interfaces:**
- Consumes: `heap_core::format::parse_header` and `sniff_unsupported` (already `pub`), and `estimate_objects` (Task 2).
- Produces:
  ```rust
  pub enum Input { Hprof, Archive(ArchiveKind) }
  pub fn sniff(path: &Path) -> Result<Input, IngestError>;       // reads ≤ 512 B; gzip → peek decoded 512 B for "ustar" at 257 → TarGz
  #[derive(Clone, Copy)] pub struct RamInfo { pub total: u64, pub available: u64 }
  impl RamInfo { pub fn current() -> Self; }                     // sysinfo
  #[derive(Serialize, Clone)] #[serde(tag = "verdict", rename_all = "snake_case")]
  pub enum RamVerdict { Fits { need: u64 }, Tight { need: u64, available: u64 } }
  pub fn ram_check(objects: u64, ram: RamInfo) -> Result<RamVerdict, IngestError>; // TooBig on refuse
  #[derive(Serialize, Clone)]
  pub struct DumpCard { pub file_name: String, pub file_size: u64, pub compressed_size: Option<u64>,
      pub format: String, pub id_size: usize, pub captured_at_ms: u64, pub sha256: Option<String>,
      pub pid: Option<u32>, pub jvm_version: Option<String>, pub main_class: Option<String>,
      pub ram: RamVerdict, pub warnings: Vec<String> }
  pub fn pid_from_name(file_name: &str) -> Option<u32>;          // java_pid<N>.hprof[.gz]
  pub fn main_class(command: &str) -> Option<String>;            // first whitespace token; strip a trailing ".jar" path to its file name
  ```

- [ ] **Step 1: Write failing tests:**
  - `sniff_kinds`: plain HPROF → `Hprof`; gz of HPROF → `Archive(Gzip)`; gz of a tar → `Archive(TarGz)`; `PK\3\4` → `Archive(Zip)`; PHD/JFR → `Unsupported` with the heap-core text; random bytes → `NotHprof`, with guidance containing the first 8 bytes as hex.
  - `ram_refuses_with_exact_guidance`: `ram_check(210_000_000, RamInfo { total: 8 GiB, available: 6 GiB })` → `TooBig`. The title is `"Not enough memory for this dump"`. The guidance equals exactly:
    `"This dump has ≈ 210 M objects and needs ≈ 8.1 GB of RAM; this computer allows 5.6 GB (70 % of 8.0 GB). Open it with `heapai analyze <file>` on a machine with at least 11.6 GB RAM."`
    The required machine is `need / 0.7`, rounded up to 0.1 GB. All figures use GB = 1024³, one decimal place.
  - `ram_tight_is_a_warning`: total 16 GiB, available 2 GiB, 50 M objects → `Tight`.
  - `ram_fits`.
  - `pid_and_main_class`:
    - `java_pid4242.hprof.gz` → `4242`;
    - `heap.hprof` → `None`;
    - `"com.acme.Main --password=x"` → `"com.acme.Main"`;
    - `"/opt/app/app.jar -Dk=v"` → `"app.jar"`.
- [ ] **Step 2:** Run — FAIL.
- [ ] **Step 3: Implement.** Write `sniff`, `ram_check` (spec §4.3 formula) and `pid_from_name` with no regex dependency.
- [ ] **Step 4:** `cargo test -p heap-ingest precheck` — PASS.
- [ ] **Step 5: Commit** `feat(heap-ingest): input sniffing, RAM pre-check and dump card types`

### Task 6: `heap_ingest::open` pipeline, reuse cache and workspace

**Precondition:** D's branch has `privacy::workspace::{root, Workspace::open}` and `privacy::redact` (D plan Tasks 1 and 4).
- Check: `git show claude/feat-d-privacy-f39de2:crates/privacy/src/workspace.rs`.
- If it's present, `git merge --no-ff claude/feat-d-privacy-f39de2` (founder-approved in spec §1) and continue.
- If not, **stop and ask the founder** (spec §10). Do not write a shim unasked.

**Files:**
- Create: `crates/heap-ingest/src/reuse.rs`, `crates/heap-ingest/src/open.rs`
- Modify: `crates/heap-ingest/src/lib.rs`, `crates/heap-ingest/Cargo.toml` (`privacy = { workspace = true, features = ["store"] }`)
- Test: `crates/heap-ingest/tests/open.rs`

**Interfaces:**
- Consumes: Tasks 1–5; `privacy::workspace::Workspace::open(root: &Path, key: &str) -> Result<Workspace, PrivacyError>`; `privacy::redact(&str, &Ctx) -> Redacted`.
- Produces:
  ```rust
  #[derive(Debug, Clone, Copy, Serialize)] #[serde(rename_all = "snake_case")]
  pub enum IngestStage { Checking, Extracting, Hashing, Reading, Indexing, Threads, Sizes }
  pub struct IngestOptions<'a> { pub root: &'a Path, pub ram: RamInfo, pub limits: Limits,
      pub free_disk: Option<u64>, pub progress: &'a (dyn Fn(IngestStage, u64, u64) + Sync), pub cancel: &'a AtomicBool }
  pub struct Opened { pub dump: HeapDump, pub card: DumpCard, pub workspace: Option<privacy::workspace::Workspace>,
                      pub hashing: Option<std::thread::JoinHandle<Option<String>>> }
  pub fn open(path: &Path, opts: &IngestOptions) -> Result<Opened, IngestError>;
  pub fn finish_hash(root: &Path, path: &Path, sha: &str, card: &mut DumpCard) -> Result<(), IngestError>; // writes index.json + <ws>/meta.json
  // reuse.rs
  pub fn lookup(root: &Path, path: &Path) -> Option<String>;     // (canonical path, size, mtime) → sha
  pub fn remember(root: &Path, path: &Path, sha: &str) -> std::io::Result<()>; // tmp + rename
  pub fn free_disk(at: &Path) -> Option<u64>;                    // sysinfo disk whose mount point is the longest prefix of `at`
  ```

- [ ] **Step 1: Write failing tests** (temp root per test; `RamInfo { total: 64 GiB, available: 64 GiB }`):
  - `plain_hprof_not_copied_and_hash_finishes`: `Opened.dump.path() == input`. `hashing.join()` gives the sha of the bytes. After `finish_hash`, `<root>/workspaces/<sha>/meta.json` exists and deserialises to a card with that sha. `<root>/workspaces/` contains no `dump.hprof`.
  - `gz_reopen_reuses_workspace`: the first open extracts. The second open emits no `Extracting` stage, and `dump.hprof`'s mtime is unchanged.
  - `same_dump_plain_and_gz_share_workspace`.
  - `missing_dump_in_workspace_reextracts` (Review Focus 2).
  - `corrupt_index_json_is_ignored_and_rewritten` (Review Focus 3).
  - `cancel_during_extract_leaves_no_partial`: no `.partial-*` remains under `<root>/workspaces`.
  - `ram_refusal_happens_before_indexing`: `RamInfo { total: 1 MiB, .. }` → `TooBig`, and the progress log has no `Indexing`.
  - `truncated_dump_opens_with_card_warning`: the warning starts `"ends early"`; `damaged` has the warning naming the offsets.
  - `card_heap_text_is_redacted`: a sysprops dump with `sun.java.command = "com.acme.Main --password=hunter2"` gives `main_class == Some("com.acme.Main")`, and the card JSON does not contain `hunter2`.
  - `stages_in_order`: `Checking`, then (gz only) `Extracting`, then `Reading, Indexing, Threads, Sizes`.
- [ ] **Step 2:** Run — FAIL.
- [ ] **Step 3: Implement `open`** in spec §4 order:
  1. `sniff`.
  2. `lookup`.
  3. For archives: on a hit with `<ws>/dump.hprof` present, use it. Otherwise create `<root>/workspaces/.partial-<16 hex from sha2 of (time, pid, counter)>/`, call `extract`, then `Workspace::open(root, &sha)` and rename the file into `ws.dir`. If the target exists, keep it and delete the partial. Delete the partial on every error path through a drop guard. Then `remember`.
  4. For a plain `.hprof` without a hit, spawn a hashing thread that reads with a 1 MiB buffer, checks cancel, and returns `Option<String>`.
  5. `estimate_objects` → `ram_check`.
  6. `HeapDump::open_with`, forwarding `Stage` → `IngestStage`.
  7. Emit `Threads(0,1)`, call `dump.threads()`, emit `Threads(1,1)`.
  8. Build the card from the header, `pid_from_name`, `system_properties(&["java.version", "sun.java.command"])`. Pass `java.version` and `main_class(...)` through `privacy::redact` with `Ctx::default()`, and keep `.text`. Add `summary().warnings` plus the truncated or damaged text.
  9. When the sha is known (archive or hit), write `meta.json` now; otherwise the caller calls `finish_hash` once `hashing` joins.
- [ ] **Step 4:** `cargo test -p heap-ingest` and clippy — PASS.
- [ ] **Step 5: Commit** `feat(heap-ingest): open pipeline with workspace reuse on D's helper`

### Task 7: Tauri `open_dump` progress, `cancel_analysis`, `dump_card`

**Files:**
- Modify: `apps/desktop/src-tauri/Cargo.toml` (dep `heap-ingest`), `apps/desktop/src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `heap_ingest::{open, finish_hash, IngestOptions, IngestStage, IngestError, DumpCard, RamInfo, Limits, reuse::free_disk}`, `privacy::workspace::root()`.
- Produces (IPC):
  - `open_dump(path, on_progress: Channel<Progress>) -> Result<Report, IngestError-as-JSON>`;
  - `cancel_analysis() -> ()`;
  - `dump_card() -> Option<DumpCard>`;
  - Rust `Progress { stage: &str, done: u64, total: u64, early_signal: Option<EarlySignal{kind, text}> }`, serialised as in `ipc/types.ts`.

- [ ] **Step 1: Write a failing unit test** in `lib.rs` `#[cfg(test)]`: `progress_maps_every_ingest_stage` asserts the mapping `Checking → "checking"`, … `Sizes → "sizes"`, and that `done` and `total` pass through. Also `ingest_error_serialises_kind_title_guidance`.
- [ ] **Step 2:** `cargo test -p heap-analyzer-ai` — FAIL.
- [ ] **Step 3: Implement.**
  - `AppState` gains `job: Mutex<Option<Arc<AtomicBool>>>` and `card: Mutex<Option<DumpCard>>`.
  - `open_dump` sets any previous job's flag (Review Focus 1), installs a new flag, and runs `heap_ingest::open` in `blocking`, sending each stage on the Channel.
  - After the threads stage, it sends `early_signal { kind: "crash_site", text: crash.summary }` if `crash_site()` is `Some`.
  - On success it sends `"done"`, stores the dump and card, and returns `report(25)`.
  - The `hashing` handle is joined on a detached thread that calls `finish_hash` and updates `state.card`.
  - A job whose flag was superseded discards its result.
  - Errors return `serde_json::to_string(&IngestError)` as the `Err` string; the command signature stays `Cmd<Report>`.
  - Append `cancel_analysis` and `dump_card` to `generate_handler!`.
- [ ] **Step 4:** `cargo test -p heap-analyzer-ai` and `cargo clippy --workspace -- -D warnings` — PASS.
- [ ] **Step 5: Commit** `feat(desktop): real open stages over the Channel, cancel_analysis, dump_card`

### Task 8: UI — progress bar, Cancel, dump card, structured errors

**Files:**
- Modify (append only): `apps/desktop/src/ipc/types.ts`, `apps/desktop/src/ipc/api.ts`, `apps/desktop/src/dev/mockIpc.ts`
- Modify: `apps/desktop/src/shell/Progress.tsx`, `apps/desktop/src/shell/Welcome.tsx`, `apps/desktop/src/App.tsx` (only `openDumpAt`, the error state, and passing `onCancel`)
- Test: `apps/desktop/src/shell/Progress.test.tsx` (new), `apps/desktop/e2e/welcome.spec.ts` (append)

**Interfaces:**
- Produces (TS):
  - `Progress.stage` gains `| "checking" | "extracting" | "hashing"`;
  - `interface DumpCard` mirrors Rust;
  - `interface OpenError { kind: string; title: string; guidance: string }`;
  - `api.cancelAnalysis(): Promise<void>`;
  - `api.dumpCard(): Promise<DumpCard | null>`;
  - `parseOpenError(e: unknown): OpenError` in `ipc/api.ts`, which falls back to `{ kind: "io", title: "That did not work", guidance: String(e) }` for non-JSON.

- [ ] **Step 1: Write failing vitest tests** in `Progress.test.tsx`:
  - `shows a determinate bar from done/total`: `role="progressbar"` with `aria-valuenow` equal to the percentage.
  - `labels new stages`: "Checking file", "Extracting archive", "Hashing".
  - `Cancel calls onCancel`.
  - `parseOpenError parses JSON and falls back`.
- [ ] **Step 2:** `pnpm test` — FAIL.
- [ ] **Step 3: Implement.**
  - **`Progress`:** takes `onCancel`. Show a determinate bar when the last event has `total > 1`, otherwise the existing pulse. Add a `Cancel` button (`btn`).
  - **`App.openDumpAt`:**
    - On error, `parseOpenError`. Kind `cancelled` clears state silently; any other kind shows `ErrorState` with `title` and `message = guidance`.
    - On success, fetch `api.dumpCard()` into state.
  - **`Welcome`** (shown while opening; a card on the Story header is out of scope): a card panel above `Progress` listing file name, size, format, ID size, captured time, PID, JVM version and main class, all through `visibleText`, plus a `Tight` RAM warning and the card warnings.
  - **Mock IPC:**
    - `open_dump` stages become `checking`, `extracting`, `reading`, `indexing`, `threads`, `sizes`, `done` with real `done/total`;
    - add `cancel_analysis` (resolves and makes the pending open reject with `{"kind":"cancelled",…}`) and `dump_card`;
    - `?mock=openfail` rejects with a JSON `{kind:"unsupported", title:"Android heap dump", guidance:"…hprof-conv…"}`;
    - add `?mock=toobig` for the RAM refusal.
- [ ] **Step 4: Write e2e tests** (append to `welcome.spec.ts`):
  - `opening shows determinate progress and Cancel returns to Welcome`;
  - `RAM refusal shows exact guidance` (`?mock=toobig`, text contains "heapai analyze");
  - `Android dump shows hprof-conv guidance`.
  - Update the existing `openfail` assertions to the new text.
- [ ] **Step 5:** `pnpm build`, `pnpm test`, `pnpm e2e` — PASS.
- [ ] **Step 6: Commit** `feat(ui): determinate open progress, Cancel, dump card, structured open errors`

### Task 9: CLI opens archives

**Files:**
- Modify: `crates/heapai/Cargo.toml` (dep `heap-ingest`), `crates/heapai/src/report.rs`
- Test: `crates/heapai/src/report.rs` `#[cfg(test)]`

**Interfaces:**
- Consumes: `heap_ingest::open` (Task 6).

- [ ] **Step 1: Write failing test** `analyze_accepts_gz`: write a gz of a synthetic dump to a temp dir, set `HEAPAI_DATA_DIR` to a temp root, and `analyze(&gz, true, 5)` returns `Ok`.
- [ ] **Step 2:** Run — FAIL ("gzip-compressed file — decompress it first").
- [ ] **Step 3: Implement.**
  - `analyze` calls `heap_ingest::open` with `RamInfo::current()` and `free_disk(root)`, printing `"{stage}…"` lines to stderr.
  - Errors print `title` and `guidance`.
  - The MCP path stays on `HeapDump::open` (spec §5).
  - `shortcut: Ctrl-C kills the process without cancel; an interrupted extraction leaves a .partial-* dir that D's purge removes after 24 h — upgrade if users report disk use.`
- [ ] **Step 4:** `cargo test -p heapai` — PASS.
- [ ] **Step 5: Commit** `feat(cli): heapai analyze opens .gz/.zip/.tar.gz dumps`

### Task 10: Gates, real-app check, security review, PR

- [ ] **Step 1:** Run these:
  - `cargo fmt --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `cargo deny check`
  - `cd apps/desktop && pnpm build && pnpm test && pnpm e2e`
  - `bash .github/scripts/hygiene.sh`

  All must PASS ("hygiene ok").
- [ ] **Step 2: Real app.** Run `cd apps/desktop && pnpm tauri dev` and open a synthetic dump from `testing/dumps/`, plus a `.gz` of it made locally and not committed. Confirm the stages Checking, Extracting, Reading, Indexing, Threads and Sizes, the bar, the dump card, and Cancel mid-index returning to Welcome. Screenshot for the PR.
- [ ] **Step 3:** Run the `security-review` skill on the branch diff. Fix findings and repeat Step 1.
- [ ] **Step 4:** Push the branch, then open a PR to `main` titled `feat(H1): dump ingestion pipeline — archives, workspace reuse, RAM pre-check, progress and cancel`. The body:
  - states that it **depends on D's PR** (merge after it);
  - lists the contract refinements (spec §9: three new `Progress` stages; `open_dump` errors as `{kind,title,guidance}` JSON);
  - notes the CLI Ctrl-C shortcut.
