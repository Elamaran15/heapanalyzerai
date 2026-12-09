# Heap-Analyzer AI: architecture and code flow

This document describes the application **as built** on `main` after the MVP (PRs #1–#19). It explains which parts exist, how they connect, and how data flows through the code for each main feature.

- For the original design rationale, read [03 architecture](03-ARCHITECTURE-TECH-STACK.md) and [04 PRD](04-PRD.md).
- For each sub-project's detailed design, read its spec in [superpowers/specs](superpowers/specs/).
- For running, debugging and changing the code, read the [developer guide](DEVELOPER-GUIDE.md).

---

## 1. The product in one picture

Heap-Analyzer AI is a **local-first** Java heap-dump (`.hprof`) analyser. It has four hard properties:

- The dump never leaves the machine unless the user approves exactly what is sent.
- The app opens **no listening network port**. The UI talks to Rust through Tauri IPC only.
- The engine is **our own** HPROF parser, written from the public format.
- Text from inside a dump is **untrusted data**. It is never rendered as HTML, and it is labelled when passed to an AI.

```mermaid
flowchart LR
  subgraph App["Desktop app: heap-analyzer-ai.exe (one process)"]
    UI["React UI<br/>apps/desktop/src"] -- "Tauri IPC (invoke + Channel)" --> Shell["Tauri commands<br/>src-tauri/src"]
  end
  Shell --> Ingest["heap-ingest<br/>archives, reuse, RAM check, sources"]
  Ingest --> Core["heap-core<br/>HPROF engine"]
  Shell --> Core
  Shell --> Priv["privacy<br/>redact, audit, settings, purge"]
  Shell --> Code["code-index<br/>tree-sitter Java"]
  Shell --> Rep["report<br/>HTML / ticket / CSV"]
  Shell --> AI["ai-core<br/>connections, evidence pack, claims"]
  CLI["heapai analyze"] --> Core
  MCP["heapai mcp (stdio)"] --> Core
  MCP -- "named pipe: session approval" --> Shell
  Agent["User's AI agent<br/>(Claude Code, Codex, Cursor…)"] -- "MCP over stdio" --> MCP
  AI -- "HTTPS (only after consent)" --> Prov["AI provider or local model"]
  AI -- "stdin (locked-down)" --> CliAgent["claude / codex CLI"]
  Core -- "memory-mapped read" --> Dump[(".hprof")]
  Ingest -- "git over HTTPS / unzip" --> Src[("Java sources")]
```

### Three programs, one engine

| Program | Binary | Source | Who uses it |
|---|---|---|---|
| Desktop app | `heap-analyzer-ai.exe` | `apps/desktop` (Tauri 2 + React) | Developers and support engineers: the main product |
| CLI | `heapai analyze <dump>` | `crates/heapai` | Scripts and CI: prints the summary, crash site, threads and top classes, as text or JSON |
| MCP server | `heapai mcp --allow-dir <dir>` | `crates/heapai` | The user's own AI agent. Read-only, and each session must be approved in the running desktop app |

---

## 2. Workspace layout

```
Cargo.toml              workspace: 8 members, all deps declared once here
crates/
  heap-core/            the engine (no I/O except the memory-mapped dump)
  heap-ingest/          opening pipeline and source providers
  privacy/              redaction, audit log, settings, workspace dir, purge, MCP gate messages
  code-index/           Java source index (tree-sitter) and resolver
  report/               pure report builders (HTML, Markdown/Jira, CSV)
  ai-core/              AI connections, keychain, cost, evidence pack, claims, chat/story
  heapai/               CLI + MCP server binary
apps/desktop/
  src-tauri/            Rust shell: every IPC command, app state, MCP approval pipe
  src/                  React UI
  e2e/                  Playwright specs (run against the mock engine)
docs/                   planning docs, ADRs, specs and plans
testing/                harness (Python), LeakLab Java fixtures; dumps/ is gitignored
.github/workflows/      ci.yml (gates) and review.yml (advisory AI review)
```

### Crate dependency graph

```mermaid
flowchart BT
  priv["privacy"]
  core["heap-core"] --> priv
  ingest["heap-ingest"] --> core
  ingest --> priv
  ci["code-index"]
  rep["report"] --> core
  rep --> priv
  ai["ai-core"] --> core
  ai --> priv
  heapai["heapai (CLI + MCP)"] --> core
  heapai --> ingest
  heapai --> priv
  desk["desktop src-tauri"] --> core
  desk --> ingest
  desk --> priv
  desk --> ci
  desk --> rep
  desk --> ai
```

`heap-core` depends only on `privacy` (for redacting previews), and `privacy` and `code-index` depend on none of the others. That keeps the engine testable on its own, with HPROF bytes built in memory.

---

## 3. The Rust crates

### 3.1 `heap-core`: the engine

| Module | Responsibility |
|---|---|
| `format.rs` | HPROF header, record tags, and the bounds-checked `Reader` over the memory-mapped file |
| `index.rs` | One sequential pass that builds the object index (`ObjEntry`, 24 bytes per object), classes, strings, GC roots and stack traces |
| `size.rs` | Shallow-size model: compressed oops, alignment (FR-ENG-14) |
| `lib.rs` | `HeapDump`: open, summary, histogram, fields, strings, threads, crash site, and the per-dump caches (`OnceLock`s) |
| `threads.rs` | Thread overview, stacks, folds, activity rules and one-line summaries, shared by the app, CLI and MCP |
| `inspect.rs` | Object summary, paged object fields, paged and sorted histogram with package roll-up |
| `search.rs` | Palette search over threads, frames and classes |
| `code.rs` | Per-source-line facts for the Code view: crash line, frame lines, locals |
| `sysprops.rs` | Selected `System.props` entries (JVM version, main class) for the dump card |
| `retention/` | Reference graph, dominator tree, retained sizes and GC-root paths (sub-project A) |
| `detect/` | Leak detectors, severity and fix guidance (sub-project B) |

**Retention (`retention/`):**
- `graph.rs` numbers the nodes and decodes successors on demand from the mapped dump, so no edge list is held in RAM.
- `dominators.rs` runs a preorder DFS, builds a predecessor CSR, and computes immediate dominators with Semi-NCA.
- `paths.rs` finds the shortest GC-root paths with a backward BFS over predecessors.
- `scratch.rs` keeps per-edge arrays in file-backed zeroed memory, which keeps the RAM budget.

The API (the roadmap's contract):
- `dominator_children(parent, offset, limit)`
- `retained_sizes(ids)`
- `retention_paths(id, max_paths)`

**Detectors (`detect/`):**
- `rules.rs` holds the MVP rules: `crash_site`, `full_buffering`, `per_key_duplication`, `captured_outer`, `static_collection`, `engine_waste`, `client_churn` and `thread_local`.
- `mod.rs` runs them **isolated**. A detector that panics or exceeds the 30 s budget is reported as `Failed` or `TimedOut`, and the others still run.
- `fixes.rs` holds our own deterministic fix guidance per detector shape (FR-FIX-01).
- Each `Finding` has:
  - `id`, `detector`, `severity`;
  - `title_plain` and `title_expert`;
  - `evidence: [Citation]`, `retained_bytes` and `fix`.
- Titles name only classes, fields and sizes, never String values or thread names.

### 3.2 `heap-ingest`: opening pipeline and sources

| Module | Responsibility |
|---|---|
| `open.rs` | `open()`: sniff → reuse lookup → extract or hash → RAM check → index → dump card |
| `archive.rs` | Safe extraction of `.hprof.gz`, `.zip` and `.tar.gz` into `out_dir/dump.hprof`, with bomb limits |
| `reuse.rs` | `workspaces/index.json`: (canonical path, size, mtime) → SHA-256, so a reopen skips hashing and extraction |
| `sidecar.rs` | The analysis cache next to the dump: `<dump name>.heapai/` holds `stamp.json` (size, mtime, SHA-256 of the first and last MiB, settings) `summary.json.gz` (what the screens show) and `state/` (the whole analysis: object table and retention arrays as raw files mapped on load, plus the tables, threads, lock waits, histogram and findings; see `heap-core/src/state.rs`), so an unchanged dump reopens complete at once. About 1.7 times the dump's size. Falls back to `workspaces/<stamp key>/heapai` when the dump's folder is read-only. It sits outside the workspace, so auto-purge does not reach it; only "Delete analysis" removes it |
| `precheck.rs` | `RamInfo` and the `DumpCard` (size, IDs, JVM, estimated RAM need vs free RAM) |
| `sources.rs` | App-wide ordered source list (`sources.json`) and materialised sources under `sources/<id>/` |
| `git.rs` | Shallow git fetch over HTTPS only (gix), with the personal access token in the OS keychain |
| `source_archive.rs` | Unpacks the source files of a `.zip` / `.tar.gz` under the same limited reader |

### 3.3 `privacy`

| Module | Responsibility |
|---|---|
| `redact.rs` + `patterns.rs` | `redact(value, ctx) -> Redacted {text, masked, reasons}`: field-name rules, secret/PII patterns with checksums, and entropy (only with a hint). The regex crate is linear-time |
| `egress.rs` | Text helpers shared by every path that sends heap text out (MCP, AI evidence pack) |
| `audit.rs` | Append-only audit log: egress, reveals, approvals |
| `settings.rs` | Privacy settings: **offline by default**, purge after 30 days, `mask_all` |
| `workspace.rs` | The one workspace directory per dump, always in app data and never next to the dump |
| `purge.rs` | Auto-purge after N days, secure delete, sweep of stale scratch files |
| `gate.rs` | MCP approval messages (`Hello`, `Decision`, `Scope`) and the per-user pipe name |

The data root is `%LOCALAPPDATA%\HeapAnalyzerAI`, overridden by `HEAPAI_DATA_DIR`. On Linux and macOS it is `XDG_DATA_HOME` or the home folder.

### 3.4 `code-index`

| Module | Responsibility |
|---|---|
| `parse.rs` | Per-file declaration extraction with tree-sitter-java. Binary names follow javac's numbering (`Outer$1`), so they match dump class names |
| `index.rs` | In-memory index of declarations per file, looked up by binary name |
| `resolve.rs` | Type-name resolution and `code_anchor(class, member?) -> CodeAnchor {path, line, confidence, source}` |
| `nav.rs` | Best-effort go-to-definition and find-references at a cursor, each target labelled with its confidence |

### 3.5 `report`

Pure functions that build text and never touch the disk. The desktop shell writes the file, through the Save dialog only.

| Module | Output |
|---|---|
| `html.rs` | Self-contained HTML: no scripts, no remote resources, CSP-locked, every string escaped (FR-RPT-01) |
| `md.rs` | Ticket text: GitHub / Azure DevOps (GFM), Linear (GFM without tables), Jira wiki markup (FR-RPT-02) |
| `csv.rs` | Values CSV with RFC 4180 quoting and a formula-injection guard (FR-RPT-03) |

Formats: `Html`, `Github`, `Ado`, `Linear`, `Jira`, `Csv`. Audience presets: `Internal`, `CustomerSafe`, `Executive`.

### 3.6 `ai-core`

| Module | Responsibility |
|---|---|
| `conn.rs` | Connection kinds: `Anthropic`, `OpenAi` (and any OpenAI-compatible or local model), `ClaudeCode`, `Codex`; tiers `Full` / `SingleShot` / `ChatOnly`; per-task models |
| `secret.rs` | API keys in the OS keychain, never in config files |
| `probe.rs` | A no-data capability probe that decides the tier (tools and JSON support) |
| `http.rs` | **The one place that sends AI HTTP.** It applies the offline gate, follows no redirects, and uses no proxy for loopback |
| `cli.rs` | Locked-down Claude Code / Codex CLI adapter: no tools, no MCP, prompt on stdin only |
| `wire.rs` | Request builders and response parsers for Anthropic Messages and OpenAI chat (pure) |
| `pack.rs` | The **evidence pack**: the exact JSON the provider receives, built at one privacy level (`Summaries`, `Redacted`, `Full`) |
| `claims.rs` | Mechanical checks of AI claims against the pack's citable set. A claim without a valid citation is rejected |
| `assess.rs` | Per-finding assessments: one request, validation, at most one repair round |
| `talk.rs` | Chat answers and the incident story, validated the same way as assessments |
| `cost.rs` | Token estimate, USD cost and the budget check |
| `store.rs` | Per-analysis AI state (`ai.json` in the workspace): assessments, chat, story, budget, spend, consents |

### 3.7 `heapai`: CLI and MCP server

- `main.rs` is the clap CLI:
  - `analyze <dump> [--json] [--top N]`;
  - `mcp --allow-dir <dir>` (repeatable; with none, nothing is allowed).
- `report.rs` holds the text output and `clean()`, which strips control and bidi characters and caps lengths.
- `mcp.rs` is the read-only MCP server (rmcp, stdio). Its tools:
  - `analyze_dump`, `get_histogram`, `get_crash_site`;
  - `list_findings`, `get_finding`;
  - `get_threads`.
- `gate.rs` asks the running desktop app to approve the session (see §5.7).

### 3.8 Desktop shell: `apps/desktop/src-tauri/src`

| File | Responsibility |
|---|---|
| `lib.rs` | `AppState`, every IPC command, startup arguments, and housekeeping at startup (auto-purge, scratch sweep, loading saved sources) |
| `ai.rs` | AI commands: connections, probe, preview, run, budget, consent, chat, story |
| `sources.rs` | Source-folder index confined to the chosen root; symlinks are not followed |
| `source_set.rs` | The ordered list of source indexes. For every lookup, the first source that answers wins |
| `mcp_gate.rs` | The app side of MCP approval: the named-pipe server and the pending-prompt queue |

`AppState` holds:
- one `Arc<HeapDump>`, the current dump path and its `DumpCard`;
- the cached `Workspace` and the `SourceSet`;
- separate cancel flags for the open job and the source-clone job.

Opening a new dump swaps the `Arc`, so calls already in flight keep a consistent view.

**IPC commands** (registered in `generate_handler!`), by area:

| Area | Commands |
|---|---|
| Open | `startup_request`, `open_dump`, `cancel_analysis`, `dump_card` |
| Memory | `histogram`, `histogram_page`, `object_summary`, `object_fields`, `dominators`, `retained_sizes`, `retention_paths` |
| Threads | `threads`, `thread_overview`, `thread_stack`, `thread_stacks` |
| Findings | `findings` |
| Code | `set_source_root`, `read_source`, `read_source_path`, `list_source_files`, `source_annotations`, `code_anchor`, `definition`, `references`, `search` |
| Sources | `add_source`, `remove_source`, `move_source`, `list_sources`, `forget_token` |
| Privacy | `reveal_value`, `privacy_status`, `set_offline`, `delete_analysis` |
| Reports | `export_preview`, `export_save` |
| MCP | `mcp_decide` |
| AI | `ai_status`, `ai_connections`, `ai_detect`, `ai_save_connection`, `ai_remove_connection`, `ai_probe`, `ai_set_active`, `ai_preview`, `ai_run`, `ai_cancel`, `ai_state`, `ai_set_budget`, `ai_override`, `ai_chat_clear` |

Every heavy command runs on `spawn_blocking`, and every list argument is bounded (ids ≤ 500, pages ≤ 1000, search ≤ 200).

---

## 4. The React UI: `apps/desktop/src`

| Folder | Contents |
|---|---|
| `main.tsx` | Applies the theme, installs the mock engine when there is no Tauri runtime (dev only), and renders `App` inside React Query |
| `App.tsx` | The workbench: title bar, activity bar, side panel, editor tabs, status bar, and command registration |
| `ipc/` | `api.ts` is **the only file that calls `invoke`**. Also `types.ts` (mirrors the Rust serde shapes), `queries.ts` (React Query hooks keyed by dump), and `escape.ts` (`visibleText`, `escapeMarkdown`) |
| `shell/` | Title bar, activity bar, side panel, tabs, status bar, command palette, Welcome, Progress, Sources panel, AI panel |
| `features/story` | Incident story: headline, what happened, memory and threads at a glance, next steps |
| `features/threads` | Thread list grouped by identical stack, call tree with folds and locals, flow map |
| `features/code` | Monaco code view, explorer, call-stack pane, crash/frame decorations, peek zone, go-to-definition and references |
| `features/memory` | Paged class histogram and the dominator tree |
| `features/findings` | Findings list, finding detail tabs, retention graph (dagre) and retention table |
| `features/inspector` | Object inspector drawer |
| `features/ai` | AI connections, egress preview, assessment badges, chat |
| `features/reports` | Export dialog |
| `features/glossary` | Glossary page and terms |
| `ui/` | Shared pieces: `Claim`, `Term` tooltips, `McpApproval`, `OfflineBadge`, … |
| `state/` | zustand stores: `prefs` (theme, Plain/Expert mode), `workspace` (tabs, layout), `selection` (shared back/forward), `findings`, `memory` |
| `app/` | Hash router, command registry and keymap |
| `dev/mockIpc.ts` | A fake engine for running the UI in a browser. Dev and test only; stripped from production builds |

Activity bar views: **Incident story**, **Threads**, **Code**, **Memory**, **Findings** and **AI assistant**, plus the **Glossary** tab.

---

## 5. Code flows

### 5.1 Startup

```mermaid
sequenceDiagram
  participant M as main.tsx
  participant A as App.tsx
  participant API as ipc/api.ts
  participant R as src-tauri lib.rs
  R->>R: setup(): spawn MCP pipe server, background purge + scratch sweep, load saved sources
  M->>M: applyThemeNow, without Tauri (dev), install dev/mockIpc
  M->>A: render inside QueryClientProvider
  A->>API: startupRequest()
  API->>R: invoke("startup_request")
  R-->>A: { dump?, sources? } from argv ("Open with" passes the dump path)
  alt dump given
    A->>A: openDumpAt(path), see 5.2
  else
    A->>A: Welcome screen (drop zone, file picker, capture commands)
  end
```

### 5.2 Opening a dump (the main path)

```mermaid
sequenceDiagram
  participant UI as App.tsx / Progress
  participant R as open_dump (lib.rs)
  participant I as heap_ingest::open
  participant H as heap-core HeapDump
  UI->>R: invoke("open_dump", { path, onProgress: Channel })
  R->>R: begin_job(): new cancel flag, cancels the previous open
  R->>I: spawn_blocking(open(path, IngestOptions{root, ram, limits, free_disk, progress, cancel}))
  I->>I: Checking: sniff format (HPROF / gz / zip / tar.gz / PHD / other)
  I->>I: reuse lookup by (path, size, mtime) → sha → existing workspace
  I->>I: Extracting (archives, with bomb limits) or Hashing (in background)
  I->>I: RAM pre-check against the dump card estimate
  I->>H: Reading / Indexing: mmap, header check, one pass builds the ObjEntry index
  H->>H: Threads, Sizes: infer the size model
  I-->>R: Opened { dump, card, hashing }
  R->>R: report(25), redact the crash-site text, apply mask_all
  R->>R: under the job lock: stale job? → Cancelled. Else swap Arc<HeapDump>, card, path
  R-->>UI: Channel: early_signal(crash_site), then "done"
  R-->>UI: Report { summary, crash_site, top_classes }
  R->>R: background: finish SHA-256 → record reuse entry, update the card
```

Things to know:
- **Progress is real.** Each `IngestStage` (`checking`, `extracting`, `hashing`, `reading`, `indexing`, `threads`, `sizes`) is sent over the Channel with `done`/`total`.
- **Cancel** sets the job's flag. A newer open also cancels the older one, and the older job's result is discarded.
- **Errors** come back as JSON `IngestError {kind, title, guidance}`, so the UI can explain damaged or unsupported input in plain words.
- If an open fails, **the previous dump stays loaded**.

### 5.3 Views pulling data after open

The UI pulls data **lazily**. Each view asks only for what it shows, through hooks in `ipc/queries.ts`.

| View | Commands | Engine |
|---|---|---|
| Incident story | `open_dump` report, `thread_overview`, `object_summary`, `findings`, `ai_state` | `crash_site`, `threads.rs`, `detect/` |
| Threads | `thread_overview`, `thread_stack`, `thread_stacks` (flow map, chunked) | `threads.rs` |
| Code | `list_source_files`, `read_source`, `source_annotations`, `code_anchor`, `definition`, `references` | `source_set.rs`, `code-index`, `code.rs` |
| Memory | `histogram_page` (200-row pages), `dominators` | `inspect.rs`, `retention/` |
| Findings | `findings`, `retained_sizes`, `retention_paths` | `detect/`, `retention/` |
| Inspector | `object_summary`, `object_fields`, `reveal_value` | `inspect.rs`, `privacy` |
| Palette (Ctrl+K) | `search` | `search.rs` + sources |

The expensive results are computed **once per dump** and cached in `OnceLock`s on `HeapDump`: the histogram, threads, line facts, retention data and findings. The first `findings()` call builds retention data if no view has yet.

### 5.4 Findings and retention

```mermaid
flowchart TD
  F["findings()"] --> R["retention: graph → dominators → retained sizes (cached)"]
  R --> D["detectors run isolated (30 s budget each)"]
  D --> FR["FindingReport { findings, runs: Ok / Failed / TimedOut }"]
  FR --> L["FindingsView: list by severity"]
  L -->|select| FD["FindingDetail tabs"]
  FD --> G["retention_paths(id) → RetentionGraph / RetentionTable"]
  FD --> C["code_anchor(class, member) → open in Code view"]
  FD --> X["Export → ExportDialog (§5.6)"]
  FD --> AS["Assess with AI (§5.8)"]
```

The user's dismissed findings are kept per dump in the `findings` store. Stored data is sanitised on load, so a malformed entry cannot break the view.

### 5.5 Sources: connecting the user's code

```mermaid
flowchart LR
  U["Sources panel:<br/>Add folder / git / archive"] --> A["add_source(spec, token?)"]
  A -->|folder| S1["index the folder"]
  A -->|git| G["offline? → refused<br/>else gix shallow HTTPS fetch<br/>PAT → OS keychain"]
  A -->|zip / tar.gz| Z["unpack sources only, limited reader"]
  G --> M["sources/id/"]
  Z --> M
  M --> S1
  S1 --> SS["SourceSet (ordered)"]
  SS --> L["every lookup: the first source that answers wins"]
  L --> CI["code-index: tree-sitter parse → binary names → CodeAnchor with confidence"]
```

The list is app-wide and persisted in `sources.json`, so it survives restarts and applies to every dump. `move_source` changes the priority, and `forget_token` removes a saved PAT. Nothing from a source is ever executed (FR-ING-18).

### 5.6 Reports and exports

1. **Preview.** `export_preview(format, preset)` calls `report::render(dump, options)`. It returns the text plus `masked_count` and the reasons. Every heap value passes through `privacy::redact`.
2. **Save.** `export_save` opens the native **Save dialog**. That is the only way a file is written; no path comes from the UI. The audit row is written first; if it fails, nothing is saved.

### 5.7 MCP session approval

```mermaid
sequenceDiagram
  participant Ag as User's agent
  participant M as heapai mcp (mcp.rs)
  participant G as gate.rs
  participant P as Named pipe (per user)
  participant S as app mcp_gate.rs
  participant U as McpApproval.tsx
  Ag->>M: tool call (e.g. get_threads)
  M->>M: scope(): decision cached for this process?
  M->>G: ask(Hello{session, client, version, pid})
  G->>P: connect (app closed → "Open the app, then retry")
  P->>S: one JSON line (10 s hello timeout)
  S->>U: event mcp-approval, window asks for attention
  U-->>S: mcp_decide(id, Deny | Summaries | Redacted) within 120 s
  S->>S: audit Approval (audit failure = deny)
  S-->>G: one JSON line Decision{scope}
  M->>M: audit the call {session, client, scope, args}, then answer
  M-->>Ag: data at that scope, heap text labelled *_untrusted
```

- **Summaries scope:** thread names and pool names go out only as `name-hash:<8hex>`.
- **Redacted scope:** values go through `redact`.
- **Never:** full values are never sent over MCP.
- **Paths:** only dumps inside `--allow-dir` can be opened. UNC, device, relative and `..` paths are refused **before** any filesystem call, because opening a UNC path on Windows would leak the user's NTLM hash. The path is then canonicalised and re-checked, which catches symlinks.
- **Pipe hardening:** the pipe is created with `first_pipe_instance` and `reject_remote_clients`.

### 5.8 AI: preview → consent → run

```mermaid
sequenceDiagram
  participant UI as features/ai (useAiFlow)
  participant P as ai_preview
  participant Run as ai_run
  participant Core as ai-core
  UI->>P: task (assess / chat / story), level, question?, chips?
  P->>Core: pack::build(dump, level, local, snippets, only)
  P->>P: tokens + cost estimate, store Pending{id, exact user text}
  P-->>UI: Preview: destination, model, level, findings, snippets, masked count, instruction-like count, tokens, cost, budget, exact payload
  UI->>UI: EgressPreview: the user sees exactly what will be sent
  UI->>Run: ai_run(preview_id, consent, remember, confirm?)
  Run->>Run: same dump, sources and connection? (else "expired")
  Run->>Run: Full level to a remote destination → user must type the destination name
  Run->>Run: offline gate, consent gate, budget check (estimate ×2 for the repair round)
  Run->>Core: assess::run / talk::run with ask() closure
  Core->>Core: first request must equal the previewed text byte for byte
  Core->>Core: each call audited BEFORE it is sent (audit fails → nothing sent)
  Core->>Core: stream answers (HTTP chat/story) with progress
  Core->>Core: claims.rs: every claim must cite the pack's evidence, one repair round
  Run->>Run: persist ai.json: spend, consent, assessments / chat / story
  Run-->>UI: RunResult
```

Key rules:
- **One run at a time.** The pending preview is taken under a lock, so two runs can't both go out.
- **CLI connections** (Claude Code, Codex) use the user's plan quota: 3 turns and a 180 s cap. Codex is flagged because it can read local files.
- **ChatOnly** connections can't do assessments, chat or story, because those need JSON claims.
- **No tool loop.** In chat, the AI cannot ask the app for more data mid-conversation. Each question sends a previewed pack. This narrows FR-AI-06 and was a deliberate safety choice in E2.
- **Spend tracking.** If a provider reports no token usage, the previewed estimate is charged so the budget still holds.

### 5.9 Privacy controls in the app

| Control | Flow |
|---|---|
| Masking | Heap strings are classified by `redact`. Masked values show as masked in the inspector, code peek and exports. `mask_all` masks everything |
| Reveal | `reveal_value(id, field)` unmasks one value and writes an audit event |
| Offline switch | The status bar badge calls `set_offline`. Offline (the default) blocks git sources and remote AI |
| Secure delete | The palette command "Delete this analysis securely…" calls `delete_analysis`, which wipes the workspace |
| Auto-purge | At startup, workspaces older than the configured number of days are purged in the background |

### 5.10 Navigation

- **Router:** `app/router.ts` maps hashes such as `#/code/<class>:<line>` and `#/threads/<serial>` to views.
- **Selection:** `state/selection.ts` is the one shared selection, with back and forward on Alt+← and Alt+→.
- **Commands:** `app/commands.ts` is the registry the palette lists. `app/keymap.ts` binds the keys (Ctrl+1…5 for Story, Threads, Code, Memory and Findings, Ctrl+K for the palette, Ctrl+B for the side panel, Ctrl+Shift+M for Plain/Expert).

---

## 6. Trust boundaries

| Boundary | Rule | Enforced in |
|---|---|---|
| Dump bytes → engine | Bounds-checked reads; errors, never panics | `format.rs` `Reader`, `index.rs` |
| Archive → disk | Limits checked on the decompressed bytes (total size, entry count); only the dump is written, to a fixed name | `heap-ingest/archive.rs`, `source_archive.rs` |
| Heap text → UI | Never HTML; hidden and bidi characters made visible | `ipc/escape.ts` `visibleText`; React text only |
| Heap text → Monaco | Markdown-escaped; hovers `isTrusted: false` | `escapeMarkdown`, `crashHoverMarkdown` |
| AI text → UI | react-markdown with `skipHtml`, no links or images; claims need a valid citation | `ui/Claim.tsx`, `ai-core/claims.rs` |
| Heap text → AI | Built only by `pack.rs` at the chosen level, redacted, labelled untrusted, previewed exactly | `ai-core/pack.rs`, `privacy/egress.rs` |
| AI network | Offline gate, no redirects, consent, budget, audit before send | `ai-core/http.rs`, `src-tauri/ai.rs` |
| Heap text → CLI/MCP | Control/bidi stripped, length-capped, `*_untrusted` labels, approval and scopes | `heapai/report.rs`, `mcp.rs`, `gate.rs` |
| Webview → files | Only indexed files under a source root; reports only through the Save dialog | `sources.rs`, `export_save` |
| Secrets | API keys and git PATs in the OS keychain only | `ai-core/secret.rs`, `heap-ingest/git.rs` |
| Webview capabilities | `core:default` and the dialog plugin only; strict CSP, no remote origins | `capabilities/default.json`, `tauri.conf.json` |

---

## 7. On-disk data

Everything lives under the data root (`%LOCALAPPDATA%\HeapAnalyzerAI`, or `HEAPAI_DATA_DIR`):

| Path | Contents |
|---|---|
| `settings.json` | Privacy settings: `offline` (default on), `purge_days` (default 30), `mask_all` |
| `audit-global.sqlite` | Audit log for events not tied to one dump (MCP calls and approvals) |
| `workspaces/index.json` | Reuse index: (path, size, mtime) → SHA-256 |
| `workspaces/<key>/` | Per-dump workspace: `meta.sqlite` (that dump's audit log), `ai.json`, extracted dump |
| `sources.json` | The ordered app-wide source list |
| `sources/<id>/` | Fetched git repositories and unpacked source archives |
| `ai/connections.json` | AI connection list without keys; keys are in the OS keychain |

The dump itself is opened in place. Only archives are extracted into the workspace.

---

## 8. Build and CI

| Command | What it does |
|---|---|
| `cargo test --workspace` | Engine, ingest, privacy, code-index, report, ai-core, CLI/MCP and Tauri-helper tests |
| `cd apps/desktop && pnpm build` | `tsc --noEmit` plus the Vite bundle |
| `cd apps/desktop && pnpm test` | vitest unit tests |
| `cd apps/desktop && pnpm e2e` | Playwright against the mock engine, including axe a11y and a perf gate |
| `cd apps/desktop && pnpm tauri build` | NSIS installer (never a plain `cargo build --release`) |

CI (`.github/workflows/ci.yml`) runs these jobs on every PR and on every push to `main`:
- `rust`: fmt, clippy `-D warnings`, tests;
- `deny`: licences and advisories;
- `ui`: build, vitest, licences;
- `hygiene`: no dumps, no `tools/`, no big files;
- `workflows`: zizmor;
- `windows`: Tauri build, clippy and tests.

`review.yml` runs an advisory AI code review when an auth secret is set.
