# MVP completion roadmap: design

**Status:** for founder review. **Date:** 2026-10-30. **Authority:** [04 PRD v0.2](../../04-PRD.md) (MVP Must-haves), [03 architecture v2](../../03-ARCHITECTURE-TECH-STACK.md), [CLAUDE.md](../../../CLAUDE.md).

## 1. Goal

Finish the PRD's **MVP Must-have** requirements that are not built yet, using parallel agent sessions. The work is split into sub-projects. Each sub-project goes through its own cycle: brainstorm, spec, plan, subagent-driven build, review, and PR.

This roadmap fixes three things so that parallel sessions do not collide:
- which sub-projects exist;
- which files each one owns;
- the contracts between them.

It does not design the internals of any sub-project. Each sub-project's own spec does that.

**Unchanged hard rules:**
- local-first, with no listening network port;
- our own engine;
- permissive licences only;
- heap text is untrusted;
- bounds-checked reads that never panic;
- dumps are never committed;
- nothing from `tools/` is used.

## 2. Already built (baseline: main @ 266bbfd)

**Engine:**
- HPROF 1.0.1–1.0.3 parsing, with 4- and 8-byte IDs;
- object index, size model and histogram;
- field and String decoding;
- threads with frame locals;
- crash site.

**Desktop UI:** the Provenance workbench (Story, Threads plus flow map, Code, Memory, Inspector, palette, and the AI panel's off state).

**Also built:**
- the `heapai analyze` CLI;
- the read-only MCP server with an `--allow-dir` check that runs before any filesystem call;
- the CI gates.

## 3. Sub-projects and waves

| Wave | ID | Sub-project | PRD requirements | Needs |
|---|---|---|---|---|
| 1 | **A** | Retention engine: references, dominator tree, retained sizes, shortest GC-root paths | FR-ENG-02, FR-ENG-03 | — |
| 1 | **D** | Privacy: redaction engine, UI masking with audited reveal, egress audit log, offline switch, workspace location and purge | FR-SEC-01/02/03/05/07/08, FR-CODE-06 | — |
| 1 | **H** | Ingestion and open pipeline: `.gz`/`.zip`/`.tar.gz` dumps with bomb limits, SHA-256 workspace reuse, RAM pre-check, validation details, damaged-input explanations, engine progress and cancel, git-over-HTTPS / zip sources, multiple sources with priority | FR-ING-02/03/04/06/08/09(MVP)/10/18/21, FR-ENG-15, §11 item 7 | — |
| 1 | **I** | Code intelligence: tree-sitter Java index, our own resolver, CodeAnchors with confidence, go-to-definition and find-references | FR-CODE-01/02/04 | — |
| 1 | **J** | Glossary tooltips and glossary page | FR-NC-03 | — |
| 2 | **B** | Detectors FR-DET-02…17 with isolation, severity and our own fix guidance | FR-DET-02…17, FR-FIX-01 | A |
| 2 | **G** | MCP per-session approval, scopes (default: no raw heap strings), audit | FR-MCP-02/03/05 | D |
| 3 | **C** | Findings list, finding detail tabs, retention graph, dominator tree view | FR-VIEW-02…05 | A, B |
| 3 | **E** | AI connections (API key, local model, agent CLI, own agent), egress preview and consent, cost and budget, schema-enforced claims, assessments, chat | FR-AI-01…18, FR-SEC-04 | D |
| 3 | **F** | Reports: sanitised HTML, Markdown/ticket, values CSV, audience presets, Save dialog only | FR-RPT-01…04/09/10, FR-NC-06 | B, C, D |

Only **MVP Musts** are in scope. Should, Could and GA items (SSH git, OAuth, Vineflower, SVN, encryption-at-rest default, and so on) stay out unless a sub-project spec makes a case for one.

## 4. File ownership in wave 1

Each wave-1 session edits only the paths it owns. Shared files get the smallest possible hook and nothing more.

| ID | Owns (creates or edits freely) | May touch minimally |
|---|---|---|
| A | new `crates/heap-core/src/retention/` (refs, dominators, paths); its tests | `index.rs`, to record outgoing references if needed; `lib.rs` (`pub mod`, cache fields reset in `set_size_model`) |
| D | new `crates/redact/` crate (rules, patterns, entropy) **or** `heap-core/src/redact.rs`, as its spec decides; UI masking in `ui/` and `features/inspector`, `features/code/PeekZone` | `ipc/types.ts` (`ValuePreview.masked` semantics), `threads.rs`/`inspect.rs`, only where previews are built |
| H | new `crates/heap-core/src/ingest/` or a new crate for archives and workspace; `src-tauri` open pipeline and source providers; `shell/Welcome`, `shell/Progress` | `HeapDump::open` signature (progress callback and cancel token), `sources.rs` |
| I | new `crates/code-index/` crate (tree-sitter, resolver); `features/code` navigation | `sources.rs` (feeds the index), `ipc/*` (new commands) |
| J | new `features/glossary/`, `ui/Term.tsx` | the Story and Threads components that show terms |

**Shared-file rule.** For `crates/heap-core/src/lib.rs`, `apps/desktop/src-tauri/src/lib.rs` (the `generate_handler!` list), `ipc/api.ts`, `ipc/types.ts` and `dev/mockIpc.ts`, a session only **appends** its own items. It never reorders or reformats other code. Merge conflicts then stay trivial.

## 5. Contracts between sub-projects

Shapes follow the reserved list in [UI proposal §11](../../ui/UI-REDESIGN-PROPOSAL.md). A sub-project spec may refine them but must keep these names.

- **A → B, C:** in heap-core:
  - `retained_size(id) -> u64`
  - `dominator_children(parent: Option<id>, offset, limit) -> {rows, total}`
  - `retention_paths(id, max_paths ≤ 10) -> {paths: Vec<Vec<PathHop{object, class_name, field}>>, weak_only}`
  - class-level retained aggregation

  Tauri commands: `dominators`, `retained_sizes`, `retention_paths`.
- **D → G, E, F:** a single function `redact(value, ctx) -> Redacted {text, masked: bool, reasons}`, plus `audit(event)`. **Every egress path (MCP, AI, export) must call it.** `ValuePreview.masked = true` means "classified sensitive and masked". `masked = false` means "checked and not sensitive", which replaces today's meaning of "not checked".
- **H → all:** `HeapDump::open` gains progress and cancel, through an `OpenOptions` value, without breaking existing callers. The workspace directory comes from one helper, in app data and never next to the dump (FR-SEC-05, shared with D). D owns purge.
- **I → C:** `code_anchor(class, member?) -> CodeAnchor {path, line, confidence, source} | unresolved`. C and the Code view use it instead of today's suffix match.
- **B → C, F, G:** `Finding {id, detector, severity, title_plain, title_expert, evidence: [Citation], retained_bytes, fix: FixGuidance}`, served by `findings()`.

## 6. How each session works

1. Branch from `main` in its own git worktree, named `feat/<id>-<slug>`.
2. Run `superpowers:brainstorming` for its sub-project, using this roadmap and the PRD as the brief.
3. Write its spec to `docs/superpowers/specs/2026-10-30-<id>-<slug>-design.md`, and **stop for founder review**.
4. After approval, run `superpowers:writing-plans`, then `superpowers:subagent-driven-development`: one implementer per task, a task review, fix rounds, and a final whole-branch review.
5. Gates before its PR:
   - `cargo fmt --check`;
   - clippy with `-D warnings`;
   - `cargo test --workspace`;
   - `cargo deny check`;
   - `pnpm build`, vitest and e2e;
   - the hygiene script;
   - new code paths covered by tests. Engine work tests against synthetic dumps built in memory.
6. Open a PR to `main`. The founder merges.

**Merge order:**
- **Wave 1:** any order. Rebase onto `main` before merging.
- **Wave 2:** starts after A (for B) and D (for G) are merged.
- **Wave 3:** starts after its dependencies are merged.

## 7. Risks

- **A's memory.** Storing outgoing references for dominators can exceed the 8 GB dev machine on large dumps. A's spec must state a bytes-per-object budget that fits FR-ENG-15 (≤ 40 B/object total), and say whether it uses a compressed or on-disk edge store.
- **H's network.** Git over HTTPS is the first outbound network use. It must go through D's offline switch, never execute anything from a source (FR-ING-18), and add no listening port.
- **I's licence.** tree-sitter and its Java grammar must pass `cargo deny`; both are expected to be MIT.
- **Parallel drift.** Contract changes are made in this roadmap first, and the affected sessions are told.

## 8. Out of scope

- GA, Should and Could items.
- Kotlin and Scala.
- Android HPROF and OpenJ9 analysis. Detecting and explaining them is in scope through H.
- Pricing and licensing features.
