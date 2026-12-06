# Sub-project H: ingestion and the open pipeline — design

**Status:** for founder review. **Date:** 2026-10-30. **Authority:** [roadmap](2026-10-30-mvp-completion-roadmap-design.md) §3–5, [04 PRD](../../04-PRD.md) FR-ING / FR-ENG-15 / J2–J3, [03 architecture](../../03-ARCHITECTURE-TECH-STACK.md) §2.2, [UI proposal](../../ui/UI-REDESIGN-PROPOSAL.md) §11 item 7, [D privacy spec](2026-10-30-d-privacy-design.md) §6–7 (branch `claude/feat-d-privacy-f39de2`).

## 1. Goal and scope

Open real-world dumps safely and visibly, and connect code from more than a local folder.

| Req | Delivered by |
|---|---|
| FR-ING-02 | `.gz`, and `.zip`/`.tar.gz` holding one dump, extracted into the workspace with disk, size, ratio and entry limits |
| FR-ING-03 | Dump card: size, format, ID size, capture time, PID / JVM version / main-class hints |
| FR-ING-04 | SHA-256 of the decompressed dump; re-opening reuses the workspace |
| FR-ENG-15 | RAM pre-check that refuses with exact guidance |
| FR-ING-21 | PHD, Android, JFR, not-a-dump, truncated and corrupt inputs explained |
| §11 item 7 | Real engine stages over the existing `Channel<Progress>`, and `cancel_analysis` |
| FR-ING-06/09 | Git over HTTPS, anonymous or PAT, shallow, branch / tag / commit |
| FR-ING-08 | Zip/tar source archives with traversal, symlink and size checks |
| FR-ING-10 | Several sources per analysis with a visible priority order |
| FR-ING-18 | Nothing from a source is ever executed |

**Founder decisions (2026-10-30):**
- One spec, **two PRs**: **H1** dump pipeline (§2–5), **H2** source providers (§6).
- RAM: refuse above 70 % of physical RAM; soft warning when currently free RAM is short; **no override**.
- Workspace reuse keeps the decompressed dump and metadata; the index is **rebuilt** on each open (no on-disk index at MVP).
- PATs live in the OS credential store, **remembered by default** (opt-out box, "Forget token").
- Code lives in a new crate `crates/heap-ingest`.
- **H builds on D's workspace helper** (`privacy::workspace`, `privacy::net_allowed`). H1 therefore merges **after D** and is developed on a branch cut from D's.

**Out of scope:** on-disk index (GA), disk-backed analysis (GA), SSH git (GA), OAuth (GA), source profiles (FR-ING-17), suggested deployed version (FR-ING-11), archives over the MCP server (it keeps refusing them, see §5).

## 2. Architecture

```
crates/heap-core/           + OpenOptions, Stage, open_with, estimate_objects, HeapError::Cancelled, Android/JFR sniff
crates/heap-ingest/         new
  src/lib.rs                open(path, opts) -> Opened { dump, card }
  src/archive.rs            gz / zip / tar.gz -> dump.hprof, streaming SHA-256, limits
  src/precheck.rs           format verdict, RAM budget, DumpCard
  src/reuse.rs              index.json cache (path, size, mtime) -> sha
  src/source/  (H2, feature "git" for git.rs)
    mod.rs                  Source, SourceKind, materialise()
    archive.rs              zip/tar source extraction with per-entry checks
    git.rs                  gix shallow fetch + checkout, isolated config
apps/desktop/src-tauri/     open_dump uses the Channel; cancel_analysis, dump_card; (H2) source_set.rs + source commands
apps/desktop/src/shell/     Progress.tsx (real bar, Cancel), Welcome.tsx (dump card, Sources panel in H2)
crates/heapai/              `analyze` opens .gz/.zip/.tar.gz through heap-ingest
```

- heap-core stays free of compression and network dependencies.
- heap-ingest depends on `heap-core` and `privacy` (store feature). There is no cycle: `privacy` does not depend on either.
- The CLI links heap-ingest **without** the `git` feature, so no network stack enters `heapai`.

## 3. Engine contract (roadmap §5)

Additive; existing callers of `HeapDump::open` do not change.

```rust
pub enum Stage { Reading, Indexing, Threads, Sizes }

#[derive(Default)]
pub struct OpenOptions<'a> {
    pub progress: Option<&'a (dyn Fn(Stage, u64, u64) + Sync)>, // stage, done, total
    pub cancel: Option<&'a AtomicBool>,
}

impl HeapDump {
    pub fn open(path: impl AsRef<Path>) -> Result<Self>;                       // = open_with(path, &Default::default())
    pub fn open_with(path: impl AsRef<Path>, opts: &OpenOptions) -> Result<Self>;
}
pub fn estimate_objects(path: impl AsRef<Path>) -> Result<u64>;               // wraps index::count_objects
// HeapError gains (appended): Cancelled
```

- `index::build` reports byte position against file length, throttled to about 1 % steps. It checks `cancel` every 4,096 records and between stages, and returns `HeapError::Cancelled`.
- `sniff_unsupported` gains JFR (`FLR\0`). Android is recognised when `index::build` meets an Android-only sub-record (0x89–0x8E, 0xC3, 0xFE): the `UnknownSubRecord` is mapped to `Unsupported` with Android guidance.
- The existing gzip/zip sniff messages stay for direct `HeapDump::open` callers (MCP), since heap-ingest decompresses before heap-core sees the file.
- Sub-project A's retention build takes `&dyn Fn(Phase, done, total)`. If A merges first, H appends a `"retention"` stage that forwards it. Otherwise A does that when it lands.

## 4. Dump pipeline (H1)

`heap_ingest::open(path, &IngestOptions { progress, cancel, ram: RamInfo })` runs:

1. **Checking.** Sniff the first bytes: plain HPROF, gzip, zip, tar (`ustar` at 257, after gzip), PHD, JFR, or unknown. Refuse unsupported formats with the §4.4 table.
2. **Reuse lookup.** `index.json` maps `(canonical path, size, mtime) → sha`. For an archive, a hit with an existing `<sha>/dump.hprof` skips extraction; for a plain `.hprof`, a hit skips hashing.
3. **Extracting** (archives only, §4.1). Output is hashed while written.
4. **Hashing** (plain `.hprof` only). A thread streams the file through SHA-256 alongside steps 5–6. Its result is written to `index.json` and `meta.json` when it finishes, and the card's `sha256` fills in late.
5. **RAM check** (§4.3).
6. **`HeapDump::open_with`.** Progress is forwarded; after the threads stage the crash site is sent as an `early_signal`.
7. Write `meta.json` (`DumpCard`) via `privacy::workspace::Workspace::open(&root, &sha)` (root = `privacy::workspace::root()`, overridable by `HEAPAI_DATA_DIR`; tests pass a temp root).

A plain `.hprof` is **never copied**: it is mapped where it is, and its workspace holds metadata only.

### 4.1 Archives and limits

- Output streams to `<root>/workspaces/.partial-<rand>/dump.hprof`, then is renamed to `<root>/workspaces/<sha>/dump.hprof`. If that already exists, the partial copy is deleted and the existing one is reused. Cancel, error or a tripped limit deletes the partial directory.
- The output name is always `dump.hprof`; archive entry names are never used as paths.
- The SHA is over the **decompressed** HPROF bytes, so `x.hprof` and `x.hprof.gz` share a workspace.

| Limit | Value | Where enforced |
|---|---|---|
| Free disk | best estimate + 2 GB before starting (zip: declared size; gz/tar.gz: 15 × compressed size) | up front |
| Free disk while writing | stop at free-at-start − 2 GB | streaming |
| Ratio | written ≤ 200 × compressed size | streaming |
| Absolute size | ≤ 256 GB | streaming |
| Entries (zip / tar) | scan ≤ 1,000 entries; exactly **one** regular file ending `.hprof` (case-insensitive) | listing |

- Directories and `__MACOSX/` are ignored; symlink, hardlink and device entries are skipped. Encrypted zip entries, nested archives, and zero or several dumps are refused, naming what was found.
- Declared sizes are never trusted (the gzip `ISIZE` wraps at 4 GB): every limit is also checked on bytes actually written.
- Tripped limits name the limit and the numbers, for example *"stopped: the archive expanded more than 200× (3.1 MB → 640 MB); this looks like a decompression bomb"*.

### 4.2 Dump card (FR-ING-03)

```rust
pub struct DumpCard {
    pub file_name: String, pub file_size: u64, pub compressed_size: Option<u64>,
    pub format: String, pub id_size: usize, pub captured_at_ms: u64,
    pub sha256: Option<String>,                // None until the hashing thread finishes
    pub pid: Option<u32>,                      // from java_pid<N>.hprof
    pub jvm_version: Option<String>,           // java.version from System props, untrusted heap text
    pub main_class: Option<String>,            // first token of sun.java.command only, untrusted heap text
    pub ram: RamVerdict, pub warnings: Vec<String>,
}
```

- Only the main class is kept, never the full command line, because it often carries `-Dpassword=…`. Heap-derived fields are passed through `privacy::redact` and rendered with `visibleText`.
- New Tauri command `dump_card()` returns it. `open_dump` still returns `Report`.

### 4.3 RAM check (FR-ENG-15)

- `need = estimate_objects × 40 B + 300 MB` base. Mapped file pages are excluded, because they are evictable. 40 B/object matches A's stated resident budget, including the 24 B index.
- `allow = 0.7 × physical RAM` (via `sysinfo`). `need > allow` refuses:
  > This dump has ≈ 210 M objects and needs ≈ 8.7 GB of RAM; this computer allows 5.6 GB (70 % of 8 GB). Open it with `heapai analyze <file>` on a machine with at least 13 GB RAM.
- `need ≤ allow` but `need > available` gives a soft warning on the card: *"Only 3.1 GB of RAM is free right now; close other apps for best results."*
- `RamInfo { total, available }` is injected through `IngestOptions` so tests need no real RAM.

### 4.4 Unsupported and damaged inputs (FR-ING-21)

| Input | Detection | Title / guidance |
|---|---|---|
| OpenJ9 PHD | existing sniff | "Not an HPROF dump (OpenJ9/IBM PHD)": use IBM tooling, or capture HPROF on HotSpot with `-XX:+HeapDumpOnOutOfMemoryError` |
| Android HPROF | Android sub-record during indexing | "Android heap dump": convert with `hprof-conv in.hprof out.hprof`; support is planned |
| JFR | `FLR\0` magic | "This is a JFR recording, not a heap dump" |
| Anything else | `NotHprof` | "Not a heap dump", with the first bytes shown as hex |
| Truncated | existing partial index | Opens with partial results; card warning "ends early at byte X of Y" |
| Corrupt records | existing `damaged_at` | Opens with partial results; warning names the byte offsets |

`open_dump` errors become JSON `{ kind, title, guidance }` instead of a bare string. Kinds: `unsupported | not_hprof | too_big | disk | bomb | archive | cancelled | io`. The UI shows them with the existing `ErrorState`; `cancelled` returns quietly to Welcome.

## 5. Desktop, CLI and MCP wiring (H1)

- **`open_dump(path, on_progress)`** sends `Progress` on every stage change and progress step.
  - `AppState` gains `job: Mutex<Option<Arc<AtomicBool>>>`.
  - `cancel_analysis()` sets it; a no-op when idle.
  - Opening a new dump cancels any running job first.
- **`Progress.stage`** (types.ts): the union is extended with `"checking" | "extracting" | "hashing"`. This is a small refinement of UI proposal §11 item 7, called out in the PR. Mock IPC is updated to match.
- **`Progress.tsx`**: a determinate bar from `done/total` (the indeterminate pulse stays for stages without a total), a **Cancel** button calling `api.cancelAnalysis`, and stage labels for the new stages.
- **Welcome**: the dump card above the progress, with the RAM warning and integrity warnings.
- **CLI**: `heapai analyze` opens archives through heap-ingest, prints stages to stderr. Ctrl-C ends the process (no cancel flag); a left-over `.partial-*` dir is removed by D's purge after 24 h.
- **MCP**: unchanged. It keeps opening only plain `.hprof` inside `--allow-dir`, so a read-only server never writes extracted dumps.

## 6. Source providers (H2)

### 6.1 Model and priority (FR-ING-10)

- `Source { id, kind: Folder{path} | Git{url, rev: Branch(String) | Tag(String) | Commit(String)} | Archive{path} }`, kept as an ordered list in `meta.json`. List order is priority: the first source with a file wins.
- Git and archive sources are materialised into `<workspace>/sources/<id>/`; folders are read where they are. Re-opening the dump restores the list.
- `src-tauri/src/source_set.rs` (new, H-owned) holds `Vec<(Source, SourceIndex)>`. `read_for_class`, `search`, `list_source_files` and `source_annotations` consult it in order. `sources.rs` itself is not changed, which leaves it to sub-project I.
- New commands (appended): `add_source(spec, on_progress)`, `remove_source(id)`, `move_source(id, up: bool)`, `list_sources()`. `set_source_root` and `--sources` keep working and replace the list with one folder.
- The Code view header shows the source a file came from.

### 6.2 Git over HTTPS (FR-ING-06/09/18)

- **gix** with blocking HTTP through reqwest + native-tls (schannel on Windows). The first H2 task is `cargo deny check` on this exact feature set; `webpki-roots` and `curl` must not enter the tree.
- **URLs:** only `https://` is accepted. URLs with userinfo are rejected ("put the token in the token field").
- **Offline:** `privacy::net_allowed()` is checked first; if offline, fail with *"Offline mode is on — switch it off in the status bar to use git sources."*
- **Fetch:** branch or tag at depth 1. A commit is fetched by ID at depth 1; if the server refuses, *"this server does not allow fetching a single commit; choose a branch or tag that contains it."*
- **Nothing executes:**
  - the repository is opened with **isolated config** (no system, global or user gitconfig), so no credential helpers, filter/LFS drivers, `core.fsmonitor`, or hooks are loaded;
  - submodules are never initialised;
  - `core.symlinks=false`, so links become plain files;
  - gix runs no hooks during fetch or checkout.
- **Limits:** received pack ≤ 2 GB and checkout ≤ 200k files, enforced while running. Cancellable through the same job flag.
- **PAT:**
  - kept in the OS keyring via `keyring` (service `HeapAnalyzerAI-git`, user = host), remembered unless the box is unticked; "Forget token" deletes it;
  - supplied only through gix's in-memory credential callback;
  - never put in URLs, `meta.json`, logs or progress text, and error text is scrubbed of it before it leaves the provider.
- **No system-git fallback** unless gix fails the licence gate or the Windows check. In that case H stops and asks the founder before using the hardened flags in doc 03 §2.2.

### 6.3 Zip/tar source archives (FR-ING-08)

- Same reader and limits as §4.1, plus ≤ 200k files and ≤ 2 GB written in total.
- Each entry name is normalised. **Skipped and counted** (the count is shown to the user):
  - absolute paths, `..`, drive letters, UNC paths, `:` (alternate data streams), Windows reserved names (`CON`, `NUL`, `COM1` …);
  - symlink, hardlink and device entries.
- Only `.java .kt .kts .gradle .xml .properties .yml .yaml` are extracted. Nothing else is needed to read code or detect modules, and it shrinks the attack surface.
- Files are created with `create_new` under the canonicalised target directory, and the final path is re-checked to be inside it.

### 6.4 UI

- A Sources panel on Welcome: one row per source with its kind, label and state, ▲/▼ buttons for priority (keyboard accessible), and Remove.
- "Add source" offers Folder (picker), Git (URL, branch/tag/commit selector, optional token with "Remember on this computer", ticked) and Archive (picker). Clone progress uses the same `Progress` component.

## 7. Testing

**heap-core** (synthetic dumps built in memory):
- progress is monotonic per stage and ends at total;
- cancel mid-index returns `Cancelled`;
- an Android sub-record yields the Android message;
- `FLR\0` gives the JFR message;
- `estimate_objects` equals the indexed count;
- `open` still behaves exactly as before.

**heap-ingest:**
- `.gz`, `.zip` and `.tar.gz` round trips hash equal to the plain file;
- re-open reuses the workspace with no second extraction (asserted via the partial dir and mtime);
- **bombs:**
  - ratio above 200×;
  - a lying gzip `ISIZE`;
  - zip declared size smaller than actual;
  - disk limit, using an injected free-space value;
  - more than 1,000 entries;
  - two dumps, or none;
  - nested and encrypted archives;
- traversal names and symlink/hardlink entries are never written for dump archives;
- cancel during extraction leaves no `.partial-*`;
- the RAM refusal message, and the soft warning, use injected `RamInfo`;
- truncated and corrupt dumps open with warnings on the card.

**H2:**
- **archives:**
  - traversal (`../`, absolute, `C:\`, UNC, ADS, `CON`), symlink and hardlink entries are skipped and counted;
  - the extension allow-list is respected;
  - file and size caps hold;
- **git:**
  - fetch from a local bare repository through a test-only transport seam (`#[cfg(test)]`; production rejects non-https);
  - branch, tag and commit selection;
  - a repo with a hook, a submodule, an LFS pointer plus `.gitattributes` filter, and a symlink: nothing runs, the submodule is absent, the pointer stays text, and the link becomes a file;
  - a planted global gitconfig filter is ignored;
  - offline mode refuses;
  - the token never appears in errors;
- **priority:** the first source wins and reordering changes the winner.

**UI:**
- vitest: `Progress` renders stages, the bar and Cancel; ErrorState renders `{title, guidance}`;
- e2e (mock IPC): real stage labels, Cancel returns to Welcome, the dump card shows; (H2) add and reorder sources.

**Gates for each PR:** `cargo fmt --check`, clippy `-D warnings`, `cargo test --workspace`, `cargo deny check`, `pnpm build`, vitest, e2e, and the hygiene script. Then `security-review` on the diff.

## 8. Dependencies

All are checked with `cargo deny` before use.

| Crate | Licence | Used for |
|---|---|---|
| `flate2` (miniz_oxide backend) | MIT/Apache-2.0 | gzip |
| `zip` (`deflate` feature only) | MIT | zip |
| `tar` | MIT/Apache-2.0 | tar |
| `sha2` | MIT/Apache-2.0 | SHA-256 (D already uses it) |
| `sysinfo` | MIT | physical/free RAM, free disk |
| `gix` (H2, minimal features) | MIT/Apache-2.0 | git |
| `reqwest` + native-tls (H2, via gix) | MIT/Apache-2.0 | HTTPS (schannel on Windows) |
| `keyring` (H2) | MIT/Apache-2.0 | PAT storage |

## 9. Changes to shared files and contracts

- **Roadmap §5 H → all:** kept as written (`OpenOptions` with progress and cancel; existing callers unchanged).
- **Workspace helper:** owned by D (`privacy::workspace`). D provides `Workspace::open(root, sha256_hex)` (64 lowercase hex) and `Workspace { dir, key }`, agreed 2026-10-30 (D plan, commit 466c589). The desktop app calls `open` with H's decompressed-bytes hash, never `for_dump`, whose file-on-disk hash would give a different key for `.gz`. D's purge leaves `index.json` alone and removes `.partial-*` older than 24 h. H1 merges after D.
- **UI proposal §11 item 7:** `Progress.stage` gains `checking | extracting | hashing`; `open_dump` errors become `{kind, title, guidance}` JSON. Both are stated in the PR.
- **Appended:** `HeapError::Cancelled`; Tauri `cancel_analysis`, `dump_card`, and in H2 the four source commands; matching `ipc/api.ts`, `ipc/types.ts` and `dev/mockIpc.ts` entries.

## 10. Risks

- **Merge order:** H1 waits for D. If D slips, H1 can carry a one-function shim `privacy::workspace::root()` behind a cfg, and drop it on rebase; the founder decides at that point.
- **gix on Windows / licence:** if the HTTPS feature set fails `cargo deny` or fetch misbehaves on Windows, H2 stops for a founder decision before any system-git fallback.
- **Hashing a plain `.hprof`** reads the whole file once more, in parallel with indexing. On a cold cache this competes for disk; the card shows the SHA when it arrives rather than delaying analysis.
- **Ratio limit 200×:** a dump made mostly of zeroed arrays could exceed it. The error names the limit, so it can be raised if real dumps hit it.
