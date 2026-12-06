# Heap-Analyzer AI: developer guide

This guide is for engineers joining the project. It covers how to run the app, how to debug it, and how a heap dump flows through the code from the moment it is opened to what appears on screen.

Read [CLAUDE.md](../CLAUDE.md) first, then [HANDOFF.md](HANDOFF.md). The current architecture and every code flow are in [ARCHITECTURE.md](ARCHITECTURE.md); sections 2 and 6 here cover the engine and UI baseline only. It holds the project's hard rules. The design documents are [03 architecture](03-ARCHITECTURE-TECH-STACK.md), [04 PRD](04-PRD.md) and the [UI proposal](ui/UI-REDESIGN-PROPOSAL.md).

---

## 1. What the product is

Heap-Analyzer AI is a **local-first** Java heap-dump (`.hprof`) analyser. The dump never leaves the machine, and the app opens **no network port**.

It ships as three programs built on one engine:

| Program | What it is | Built from |
|---|---|---|
| Desktop app (`heap-analyzer-ai.exe`) | Tauri 2 shell + React/Monaco UI, the main product | `apps/desktop` |
| CLI (`heapai analyze`) | Prints the summary, crash site, threads and top classes | `crates/heapai` |
| MCP server (`heapai mcp`) | Read-only tools so the user's own AI agent (Claude Code, Codex, Cursor…) can query a dump | `crates/heapai` |

All three call the same Rust engine, `crates/heap-core`, which is **our own HPROF parser** written from the public format.

```mermaid
flowchart LR
  subgraph Desktop["Desktop app (one process)"]
    UI["React UI<br/>apps/desktop/src"] -- "Tauri IPC (invoke)" --> Shell["Tauri commands<br/>src-tauri/src/lib.rs"]
  end
  Shell --> Core["heap-core<br/>HPROF engine"]
  CLI["heapai analyze"] --> Core
  MCP["heapai mcp<br/>(stdio)"] --> Core
  Agent["User's AI agent"] -- "MCP over stdio" --> MCP
  Core -- "memory-mapped read" --> Dump[(".hprof file")]
  Shell -- "reads .java files" --> Src[("Source folder")]
```

---

## 2. Repository map

| Path | What lives there |
|---|---|
| `crates/heap-core/src/format.rs` | HPROF header and record tags, and the bounds-checked `Reader` |
| `crates/heap-core/src/index.rs` | The single pass that builds the object index (`ObjEntry`, 24 bytes per object) |
| `crates/heap-core/src/size.rs` | Shallow-size model (compressed oops, alignment) |
| `crates/heap-core/src/lib.rs` | `HeapDump`: open, summary, histogram, fields, strings, threads, crash site, and the per-dump caches |
| `crates/heap-core/src/threads.rs` | Thread overview, stacks, folds, activity rules and one-line summaries |
| `crates/heap-core/src/inspect.rs` | `object_summary`, `object_fields`, `histogram_page` (paged, sorted, package roll-up) |
| `crates/heap-core/src/search.rs` | Palette search over threads, frames and classes |
| `crates/heap-core/src/code.rs` | Per-source-line facts (crash line, frame lines, locals) for the Code view |
| `crates/heap-core/tests/` | `synthetic.rs` builds HPROF bytes in memory; `real_dumps.rs` is opt-in |
| `crates/heapai/src/` | `main.rs` (clap CLI), `report.rs` (text output and `clean()`), `mcp.rs` (MCP server) |
| `apps/desktop/src-tauri/src/lib.rs` | Every Tauri IPC command, the app state and startup arguments |
| `apps/desktop/src-tauri/src/sources.rs` | Source-folder index (confined to the chosen root) |
| `apps/desktop/src/ipc/` | `api.ts` (the **only** file that calls `invoke`), `types.ts`, `queries.ts` (React Query hooks), `escape.ts` (`visibleText`, `escapeMarkdown`) |
| `apps/desktop/src/shell/` | Title bar, activity bar, side panel, tabs, status bar, palette, welcome, progress, AI panel |
| `apps/desktop/src/features/` | `story/`, `threads/` (including `flow/`), `code/`, `memory/`, `inspector/` |
| `apps/desktop/src/state/` | zustand stores: `prefs`, `workspace` (tabs, layout), `selection` (shared back/forward history) |
| `apps/desktop/src/app/` | Hash router, command registry and keymap |
| `apps/desktop/src/dev/mockIpc.ts` | A fake engine for running the UI in a browser. **Dev only**; the production build strips it |
| `apps/desktop/e2e/` | Playwright specs (run against the mock), including the a11y and perf gates |
| `testing/harness/` | Python tools: synthetic dump writer, golden-set runner, robustness and security probes |
| `testing/fixtures/java/` | "LeakLab": small Java programs that reproduce leak patterns, used to make real dumps |

---

## 3. Prerequisites (Windows)

| Tool | Version | Why |
|---|---|---|
| Rust | stable (edition 2024), in `~/.cargo/bin` | engine, CLI and Tauri shell |
| Node.js | 24.x | UI toolchain |
| pnpm | 12.15.0 (`npm i -g pnpm@12.15.0`) | the UI uses `pnpm-lock.yaml` |
| WebView2 | ships with Windows 11 | the desktop window |
| JDK 21+ | optional | to produce real heap dumps |
| Python 3 | optional | `testing/harness` tools |
| cargo-deny | optional (`cargo install cargo-deny --locked`) | the licence and advisory gate, same as CI |

Install the UI dependencies once:

```bash
cd apps/desktop && pnpm install
```

---

## 4. How to run it

### 4.1 UI only, in a browser (fastest loop, no dump needed)

```bash
cd apps/desktop && pnpm dev
```

Open http://localhost:1420. With no Tauri runtime present, `main.tsx` installs `dev/mockIpc.ts`, a fake engine serving a realistic OOM incident. URL switches select other scenarios:

| URL | Scenario |
|---|---|
| `/` | Default incident, with sources connected |
| `?mock=empty` | Welcome screen (no dump opened) |
| `?mock=nosources` | No source folder connected |
| `?mock=nopeek` | Backend without the explorer and peek commands |
| `?mock=openfail` | Opening a dump fails (error screen) |
| `?mock=fail` | Engine calls fail with a real error |
| `?mock=big` | 2,000 threads × 200 frames and a 1M-class histogram (virtualisation and paging) |

### 4.2 The real desktop app, in development

```bash
cd apps/desktop && pnpm tauri dev
```

This starts Vite and the Rust shell together, with hot reload for the UI. Open a dump by drag-and-drop or the file picker. You can also pass startup arguments, which is also what Windows "Open with" does:

```
heap-analyzer-ai.exe <dump.hprof> --sources <java-source-folder>
```

### 4.3 Build the desktop app

```bash
cd apps/desktop && pnpm tauri build --no-bundle   # just the exe, UI embedded
cd apps/desktop && pnpm tauri build               # NSIS installer
```

> **Never** build the desktop app with plain `cargo build --release`. Without the Tauri CLI the exe loads the UI from `localhost:1420` and shows "can't reach this page". A compile-time guard rejects that build.

### 4.4 CLI

```bash
cargo build --release -p heapai
target/release/heapai analyze path/to/dump.hprof            # text
target/release/heapai analyze path/to/dump.hprof --json     # JSON
```

### 4.5 MCP server (for an AI agent)

```bash
target/release/heapai mcp --allow-dir D:\dumps
```

The server only opens dumps inside the `--allow-dir` folders. With no `--allow-dir`, it refuses every path. `.mcp.json` at the repo root already registers it for Claude Code against `testing/dumps`.

Each `heapai mcp` process is one session that the user must approve in the **running desktop app**. On its first tool call it connects to the pipe `\\.\pipe\heapai-mcp-<user>`, and the app shows a prompt with three choices: Deny, Allow summaries, or Allow redacted values. With the app closed, every call is refused with "open the app and retry". In the summaries scope, thread names go out only as `name-hash:` values. Every call is audited with its session, client, scope and arguments. Design: `docs/superpowers/specs/2026-11-06-g-mcp-scopes-design.md`.

### 4.6 Getting a heap dump to test with

**Never commit a dump.** Dumps can hold personal data. `.gitignore` excludes them, and the CI `hygiene` job fails if one is committed.

- **From a running JVM:** `jcmd <pid> GC.heap_dump C:\dumps\app.hprof`
- **On OutOfMemoryError:** start the JVM with `-XX:+HeapDumpOnOutOfMemoryError -XX:HeapDumpPath=C:\dumps`
- **Synthetic, any size, no JVM needed:** `py testing\harness\synth_hprof.py out.hprof --nodes 100000`. It also writes `out.expected.json` with the ground truth.
- **LeakLab golden set:** `py testing\harness\make_dumps.py <spec>` builds dumps from `testing/fixtures/java` (needs a JDK).

Put local dumps in `testing/dumps/`, which is gitignored.

---

## 5. How to debug

### 5.1 UI (TypeScript/React)

- **In the browser with the mock:** use normal browser devtools (F12) on `pnpm dev`. Every IPC call goes through `src/ipc/api.ts`, so a breakpoint there sees all engine traffic. The mock's responses are in `src/dev/mockIpc.ts`.
- **Inside the real app:** in `pnpm tauri dev`, right-click → **Inspect** (or Ctrl+Shift+I) opens the WebView2 devtools. Release builds have devtools disabled.
- **React Query cache:** queries are keyed by dump path (`["thread-stack", dump, serial]` and so on; see `src/ipc/queries.ts`). If a view shows stale data, check the key first.
- **Unit tests:** `pnpm test` runs once; `pnpm vitest` watches. Run one file with `pnpm vitest run src/features/threads/rows.test.ts`.
- **E2E:** `pnpm e2e` runs headless. `pnpm exec playwright test --ui` gives time-travel debugging, and `pnpm exec playwright test e2e/threads.spec.ts --debug` steps through one spec. Stop any stale `pnpm dev` first, because Playwright reuses a running server on :1420.

### 5.2 Rust engine and Tauri shell

- **Engine tests:** `cargo test -p heap-core`. Add `-- --nocapture` to see `println!` output. `tests/synthetic.rs` shows how to build a tiny HPROF in memory, which is the best way to reproduce a parser bug.
- **Against a real dump:**

  ```bash
  set HEAPAI_REAL_DUMP=D:\dumps\app.hprof
  cargo test -p heap-core --test real_dumps -- --ignored --nocapture
  ```

- **Quickest probe:** `cargo run -p heapai -- analyze D:\dumps\app.hprof --json`. This uses the same engine as the app, without a UI.
- **Step-debugging (VS Code):** install the CodeLLDB or C/C++ extension. Debug a test with a "cargo test" launch config. For the app, run `pnpm tauri dev`, then attach the debugger to `heap-analyzer-ai.exe` (Run → Attach to Process).
- **An IPC error in the UI** shows the Rust `Err(String)` text verbatim. Search for that message in `src-tauri/src/lib.rs` or `heap-core`.
- **Lint like CI:** `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`.

### 5.3 MCP server

Drive it from Claude Code using `.mcp.json`. Or run `heapai mcp --allow-dir testing\dumps` and send it JSON-RPC over stdin. Its diagnostics go to stderr; stdout carries the protocol only.

---

## 6. Code flow

### 6.1 Startup

```mermaid
sequenceDiagram
  participant M as main.tsx
  participant A as App.tsx
  participant API as ipc/api.ts
  participant R as src-tauri lib.rs
  M->>M: applyThemeNow(); in dev without Tauri, install dev/mockIpc
  M->>A: render inside QueryClientProvider (no retries, no refetch on focus)
  A->>API: startupRequest()
  API->>R: invoke("startup_request")
  R-->>A: { dump?, sources? } from the command line
  alt dump given
    A->>A: openDumpAt(path), see 6.2
  else no dump
    A->>A: show Welcome (drop zone, picker, capture commands)
  end
```

### 6.2 Opening a dump: the main path

```mermaid
sequenceDiagram
  participant UI as App.tsx openDumpAt
  participant R as open_dump (src-tauri)
  participant H as HeapDump::open (heap-core)
  UI->>UI: guard against a second open; show Progress
  UI->>R: invoke("open_dump", { path, onProgress: Channel })
  R->>H: spawn_blocking(HeapDump::open(path))
  H->>H: memory-map the file (memmap2)
  H->>H: format.rs: check the "JAVA PROFILE 1.0.x" header and ID size
  H->>H: index.rs: one pass over records builds ObjEntry index, classes, strings, roots, stack traces
  H->>H: size.rs: infer the size model (compressed oops etc.)
  H-->>R: HeapDump (wrapped in Arc, stored in AppState)
  R-->>UI: Report { summary, crash_site, top_classes }
  UI->>UI: clear the React Query cache, set report, show Story
```

Key points:
- **Everything heavy runs on `spawn_blocking`.** The UI thread never waits on parsing.
- **`AppState` holds one `Arc<HeapDump>`.** Opening a new dump swaps the `Arc`, so calls already in flight keep a consistent view. If the open fails, the previous dump is kept.
- **Every read is bounds-checked.** A malformed dump returns `HeapError` and never panics.
- **Expensive results are cached once per dump** in `OnceLock`s on `HeapDump`: the histogram, threads, line facts, plus a single-entry sorted histogram view. `set_size_model` clears them.
- **Progress and cancel are real.** `open_dump` now goes through `heap_ingest::open`, which sends each stage over the Channel; see [ARCHITECTURE.md §5.2](ARCHITECTURE.md#52-opening-a-dump-the-main-path).

### 6.3 After open: each view and its IPC calls

The UI pulls data **lazily**. Each view asks for only what it shows, through React Query hooks in `ipc/queries.ts`.

| View (activity bar) | Hooks / API | Rust command | Engine code |
|---|---|---|---|
| **Story** (`features/story`) | report, `useThreads`, `useLargestLocal` | `open_dump`, `thread_overview`, `object_summary` | `crash_site`, `threads.rs` |
| **Threads** (`features/threads`) | `useThreads`, `useThreadStack`, chunked `threadStacks` (flow map) | `thread_overview`, `thread_stack`, `thread_stacks` | `threads.rs` (activity rules, folds, summaries) |
| **Code** (`features/code`) | `useSource`, source files, annotations | `set_source_root`, `read_source`, `list_source_files`, `source_annotations` | `sources.rs` (files), `code.rs` (line facts) |
| **Memory** (`features/memory`) | `useHistogramPages` (one query per 200-row page) | `histogram_page` | `inspect.rs` (sorted view cache) |
| **Inspector** (`features/inspector`) | object summary and field pages | `object_summary`, `object_fields` | `inspect.rs` |
| **Palette** (Ctrl+K) | `search` | `search` | `search.rs` + `sources.rs` |
| **AI assistant** | connections, preview, run, chat | `ai_*` commands | `ai-core`; see [ARCHITECTURE.md §5.8](ARCHITECTURE.md#58-ai-preview--consent--run) |

How the threads data flows (the founder's key view):

```mermaid
flowchart TD
  A["thread_overview()"] --> B["One row per thread:<br/>state, activity, summary, stack_hash, strip"]
  B --> C["ThreadList groups threads by stack_hash"]
  C -->|"user expands a row"| D["thread_stack(serial)"]
  D --> E["frames + origins (app/lib/jdk)<br/>+ folds + locals"]
  E --> F["CallTree renders folds, frames, locals"]
  F -->|"click a frame"| G["Code view opens Class:line"]
  F -->|"Inspect a local"| H["Object inspector drawer"]
```

### 6.4 Navigation and selection

- **Router:** `app/router.ts` maps hashes such as `#/code/<class>:<line>` and `#/threads/<serial>` to views (`toHash`/`parseHash`).
- **Selection:** `state/selection.ts` is the one selection every view reads and writes. Its history gives back and forward on Alt+← and Alt+→. The object inspector opens when the selection is an object.
- **Commands:** `app/commands.ts` is the command registry the palette lists, and `app/keymap.ts` binds keys to commands (tinykeys).

### 6.5 Trust boundaries (read before changing any of them)

| Boundary | Rule | Where it is enforced |
|---|---|---|
| Dump bytes → engine | Bounds-checked reads; errors, never panics | `format.rs` `Reader`, `index.rs` |
| Heap text → UI | Never rendered as HTML; hidden and bidi characters made visible | `ipc/escape.ts` `visibleText`; React text only |
| Heap text → Monaco hovers | Markdown-escaped, including `:` and `@` so no autolinks; hovers `isTrusted: false` | `escapeMarkdown`, `crashHoverMarkdown` |
| AI text → UI | react-markdown with `skipHtml`, no links or images; claims need at least one citation | `ui/Claim.tsx` |
| Heap text → CLI/MCP | Control and bidi characters stripped, length-capped; MCP fields labelled `*_untrusted` | `heapai/src/report.rs` `clean()`, `mcp.rs` |
| MCP session → data | Nothing is sent until the user approves the session in the app. The approval is held per process, never by the client's self-declared name. Thread names are hashed (summaries scope) or redacted. Every call is audited first, and nothing is sent if the audit fails | `heapai/src/gate.rs`, `mcp.rs` `scope`/`call`, `src-tauri/src/mcp_gate.rs`, `ui/McpApproval.tsx` |
| MCP args → files | Only dumps inside `--allow-dir`. Remote (UNC), device, relative and `..` paths are refused **before** any filesystem call, because on Windows opening a UNC path would leak the user's NTLM hash. The path is then canonicalized and re-checked, which catches symlinks | `heapai/src/mcp.rs` `precheck` and `open` |
| Webview → source files | Reads only indexed files under the chosen source root; symlinks not followed | `src-tauri/src/sources.rs` |
| IPC list sizes | All lists bounded (ids ≤ 500, pages ≤ 1000, search ≤ 200) | `src-tauri/src/lib.rs` |
| Webview capabilities | Only `core:default` and the open-file dialog; strict CSP, no remote origins | `capabilities/default.json`, `tauri.conf.json` |

---

## 7. Making changes

### Adding an IPC command (checklist)

1. Implement it in `heap-core` if it reads the dump, with a test in `tests/synthetic.rs`.
2. Add a `#[tauri::command]` in `src-tauri/src/lib.rs`. Put the work on `blocking(...)`, bound every list, and **register it in `generate_handler!`**. A missing registration only shows up in the real app, never in the mock.
3. Add the TS type to `ipc/types.ts`, matching the Rust serde shape (`snake_case`).
4. Add the wrapper to `ipc/api.ts` (the only `invoke` site), and a hook to `ipc/queries.ts` with a dump-scoped key.
5. Serve it in `dev/mockIpc.ts` so the browser loop and the e2e tests keep working.
6. Render heap text only through `visibleText` (React text) or `escapeMarkdown` (Monaco).

### Dependencies

- **Rust:** add to the root `Cargo.toml` `[workspace.dependencies]`, then run `cargo deny check`.
- **npm:** MIT, Apache, BSD or ISC only; pin an exact version; then run `pnpm licenses:check`.
- No runtime CDNs.

---

## 8. Tests and CI

| Command | What it covers |
|---|---|
| `cargo test --workspace` | Engine unit and synthetic-dump tests, CLI, Tauri helpers |
| `cd apps/desktop && pnpm test` | About 195 vitest unit tests |
| `cd apps/desktop && pnpm e2e` | About 51 Playwright tests, including axe a11y in both themes and the expand/collapse p95 < 200 ms gate |
| `cargo deny check` | Licences, bans, sources and RustSec advisories |
| `bash .github/scripts/hygiene.sh` | No dumps, `tools/` or files over 5 MB tracked |

### Checking the engine against Eclipse MAT

MAT is a local test tool only (EPL-2.0; never shipped, never called by the product). Reference figures per dump live
in `testing/oracles/mat/`; every difference and why is in `testing/oracles/DIFFERENCES.md`.

```bash
# 1. Capture MAT's figures (only when the dumps change; ~20 s per XS dump, minutes for m-synth)
python -I testing/harness/mat_oracle.py capture --mat <MAT folder> --dumps testing/dumps
python -I testing/harness/test_mat_oracle.py          # the capture script's own tests
# 2. Gate: dumps under 60 MB run in every `cargo test -p heap-core`; add --include-ignored for the rest
HEAPAI_DUMPS_DIR=testing/dumps cargo test --release -p heap-core --test mat_oracle -- --include-ignored --nocapture
# 3. Benchmark: rewrites testing/oracles/BENCHMARK.md (notes in BENCHMARK-NOTES.md)
HEAPAI_DUMPS_DIR=testing/dumps cargo test --release -p heap-core --test mat_oracle -- --ignored --nocapture mat_benchmark
```

With no dumps on disk (CI) the gate prints `skipped` and passes. A dump whose size no longer matches its reference
fails with "regenerate". An accepted difference in `known-differences.json` that stops occurring fails too, so remove
it when a fix lands.

CI (`.github/workflows/ci.yml`) runs on every PR and every push to `main`:

| Job | Runner | What it runs |
|---|---|---|
| `rust` | Linux | fmt, clippy `-D warnings` and tests for heap-core and heapai |
| `deny` | Linux | cargo-deny |
| `ui` | Linux | frozen install, build, vitest, licence check |
| `hygiene` | Linux | the hygiene script |
| `workflows` | Linux | zizmor |
| `windows` | Windows | `pnpm tauri build --no-bundle`, plus clippy and tests for the Tauri crate, plus the release CLI build |

Every action is pinned to a commit SHA. Dependabot proposes weekly grouped updates for cargo, npm and actions.

---

## 9. Status

All MVP Must-have sub-projects are built and merged. See [HANDOFF.md](HANDOFF.md) for what is built, what is not verified, and the next candidates.
