# Heap-Analyzer AI: handoff

**As of:** 2026-11-12, `main` @ `126f565` (after PR #19). **Owner:** the founder (GitHub `Elamaran15`). **Repository:** private, `Elamaran15/heapanalyzerai`.

This is the starting point for anyone, human or AI agent, who picks up the project. Read it first, then follow the links.

| Read next | For |
|---|---|
| [CLAUDE.md](../CLAUDE.md) | The hard rules. **Non-negotiable** |
| [USER-GUIDE.md](USER-GUIDE.md) | Which program to start and how to use the app |
| [ARCHITECTURE.md](ARCHITECTURE.md) | The crates, the UI, every code flow and the trust boundaries, as built |
| [DEVELOPER-GUIDE.md](DEVELOPER-GUIDE.md) | Running, debugging, adding an IPC command, tests and CI |
| [04-PRD.md](04-PRD.md) · [03-ARCHITECTURE-TECH-STACK.md](03-ARCHITECTURE-TECH-STACK.md) | The requirements and the original design |
| [superpowers/specs/](superpowers/specs/) · [superpowers/plans/](superpowers/plans/) | The design spec and build plan of each sub-project |

---

## 1. Where the project stands

**All MVP Must-have sub-projects in the [roadmap](superpowers/specs/2026-10-30-mvp-completion-roadmap-design.md) are built and merged.** The product is a working local-first heap-dump analyser:
- a desktop app;
- a CLI;
- a read-only MCP server with in-app approval;
- optional AI with an exact egress preview, consent, a budget and cited claims.

| ID | Sub-project | PR |
|---|---|---|
| — | Provenance workbench UI and engine IPC (baseline) | #1 |
| — | MCP UNC-path NTLM-leak fix, developer guide | #3 |
| J | Glossary tooltips and page (FR-NC-03) | #4 |
| A | Retention engine: dominators, retained sizes, GC-root paths (FR-ENG-02/03) | #5 |
| D | Privacy: redaction, audited reveal, audit log, offline switch, secure delete | #7 |
| H1 | Ingestion: archives, workspace reuse, RAM pre-check, progress and cancel | #8 |
| I | Code intelligence: tree-sitter index, resolver, CodeAnchors, navigation | #9 |
| B | Detectors, severity and fix guidance (FR-DET-01…10, 16, 17, FR-FIX-01) | #10 |
| G | MCP per-session approval, scopes and audit (FR-MCP-02/03/05) | #14 |
| C | Findings list, finding detail, retention graph, dominator tree (FR-VIEW-02…05) | #15 |
| F | Reports: HTML, ticket Markdown/Jira, values CSV, presets, Save-dialog export | #16 |
| E1 | AI connections, egress consent, budget, claims, assessments | #17 |
| H2 | Git and archive source providers with ordered priority | #18 |
| E2 | AI chat and incident summary | #19 |
| — | CI: ponytail review (#6), zizmor pin fix (#13); Dependabot bumps (#2, #11, #12) | |

Each PR passed CI: fmt, clippy `-D warnings`, the tests, cargo-deny, the UI build, vitest, hygiene, zizmor, and the Windows Tauri build. Each sub-project also had its own code review and security review before its PR.

### 1.1 What has **not** been verified

These were not done after the last merges, and should be the first thing a new owner does:

1. **The full app end to end on `main`, with a real dump.**
   - Run `pnpm tauri dev`, then open a real `.hprof`.
   - Connect a source and walk every view.
   - Run a detector-heavy dump (LeakLab).
   - Export each report format, and run one AI request with a local model.
2. **The full e2e suite on `main`:** `pnpm e2e`. CI does not run Playwright; each sub-project ran it locally on its own branch.
3. **The installer:** `pnpm tauri build`. Install on a clean Windows user, check "Open with", then uninstall.
4. **Large dumps:** a multi-GB dump on an 8 GB machine, to check the RAM pre-check and the retention scratch files under memory pressure.

---

## 2. Decisions already made (don't relitigate without the founder)

| Decision | Why |
|---|---|
| Own HPROF engine; other analysers only as test oracles | Licence freedom (P1) |
| Permissive licences only; no runtime CDNs | P3 |
| No listening network port; UI ↔ core via Tauri IPC | Security and enterprise trust |
| Offline by default | Dumps hold secrets; network use is opt-in |
| **AI chat has no tool loop** (narrows FR-AI-06) | Every question sends one exactly-previewed evidence pack. The AI can't pull more data mid-chat, so what is previewed is exactly what is sent. Revisit only with a design that keeps the exact preview |
| Full values are never sent over MCP | That needs an org policy, which is not in the MVP (G spec) |
| MCP approval uses a per-user Windows named pipe | No port. On Linux and macOS, `heapai mcp` refuses every call ("open the app") because there is no pipe there yet |
| SonarCloud review **skipped** | Founder's choice. The advisory `review.yml` (ponytail) runs instead, when a Claude auth secret is set |
| PRs are merged with **Squash and merge**, one at a time | A linear history. A branch built on another PR conflicts after that PR is squashed: merge `origin/main` and keep main's version of that PR's code |

---

## 3. Known gaps and the next candidates

### Out of the MVP by design

These are GA, Should or Could items, or were kept out by the roadmap:

- detectors FR-DET-11…15;
- SSH git and OAuth for sources;
- source profiles (FR-ING-17) and a suggested deployed version (FR-ING-11);
- an on-disk index and disk-backed analysis, for dumps bigger than RAM;
- encryption at rest by default (FR-SEC-06);
- a full settings page;
- Kotlin and Scala sources;
- Android HPROF and OpenJ9 analysis (they are only detected and explained);
- pricing and licensing.

### Real follow-ups worth doing

1. **MCP approval on Linux and macOS:** a Unix domain socket with user-only permissions, in `privacy::gate` and `mcp_gate.rs`.
2. **Run e2e in CI.** Add a Playwright job to `ci.yml` against the mock engine.
3. **Release pipeline:** code signing, version bump, installer artefact on tag, update channel.
4. **An AI tool loop**, only if the founder wants FR-AI-06 in full. It needs a design that keeps the exact-payload preview and per-call consent.
5. **Golden-set accuracy run.** Run `testing/harness` against the LeakLab dumps, and record the precision and recall of each detector.

---

## 4. How to work on this repository

### 4.1 Hard rules (from CLAUDE.md, repeated because they matter)

- **Never** use, port or open anything under `tools/`, `testing/fixes/` or `testing/work/`: private local folders, gitignored and not part of this product. Use no company names from private sources anywhere.
- **Never** commit `*.hprof` or anything in `testing/dumps/`. CI's hygiene job fails if you do.
- Permissive licences only:
  - Rust: `cargo deny check`;
  - npm: MIT, Apache, BSD or ISC, checked with `pnpm licenses:check`.
- Heap content is untrusted:
  - never render it as HTML;
  - label it for AI and MCP;
  - every engine read is bounds-checked and never panics.
- Never build the desktop app with plain `cargo build --release`. Use `pnpm tauri build`.
- The repository stays **private**. Don't handle the founder's GitHub credentials or real API keys; they sign in themselves.

### 4.2 Shared files are append-only

These files are touched by every feature:
- `apps/desktop/src-tauri/src/lib.rs` (the `generate_handler!` list);
- `crates/heap-core/src/lib.rs`;
- `ipc/api.ts`, `ipc/types.ts`, `dev/mockIpc.ts`, `App.tsx`.

**Append** your items; never reorder or reformat other code. Conflicts then stay trivial.

### 4.3 Adding a feature

1. Brainstorm, then write a spec in `docs/superpowers/specs/`, then get founder review.
2. Write a plan in `docs/superpowers/plans/`, then build it task by task.
3. Run every gate locally:

   ```bash
   cargo fmt --all --check
   ```

   ```bash
   cargo clippy --workspace --all-targets -- -D warnings
   ```

   ```bash
   cargo test --workspace
   ```

   ```bash
   cargo deny check
   ```

   ```bash
   cd apps/desktop && pnpm build && pnpm test && pnpm e2e
   ```

   ```bash
   bash .github/scripts/hygiene.sh
   ```

4. Open a PR to `main` in your own branch or worktree. The founder merges it with Squash and merge.

For a new IPC command, follow the checklist in the [developer guide §7](DEVELOPER-GUIDE.md#7-making-changes). Implement it in heap-core with a synthetic-dump test, then do the Tauri command, `types.ts`, `api.ts`, `queries.ts` and the mock.

### 4.4 Practical tips for this machine (8 GB RAM, Windows)

- **Don't run `tsc -b`** in `apps/desktop`. It writes stray `.js` files next to the sources, which break vitest and the build. Use `pnpm build`, which runs `tsc --noEmit`.
- **Run one cargo build at a time.** Two sessions compiling at once exhaust RAM and fight over cargo's package-cache lock. Test per crate (`cargo test -p heap-ingest`) rather than the whole workspace when RAM is low.
- **Commit before long test runs.** An app restart or a usage limit kills background tasks.
- **Run e2e on a private port** when another dev server is up. Use a temporary Playwright config that spreads `./playwright.config` with `vite --port 14xx --strictPort`, and use `--retries 1` because a cold Vite start can time out the first `goto`.
- **Windows Defender** scanning `target/` slows Rust builds a lot. The owner can exclude `D:\Projects\OOM-Analyzer\target` in Windows Security.
- **A stale `.git/refs/remotes/origin/main.lock`** after a crashed fetch blocks `git pull`. Delete it only when no git process is running.

---

## 5. Repository and branch state

- `main` is the only branch that matters. Every feature branch is merged.
- The old local and remote feature branches (`feat/*`, `claude/*`, about 20 each) can be deleted at any time.
- All agent worktrees under `.claude/worktrees/` have been removed, and all build sessions are archived.
- `.mcp.json` registers the MCP server for Claude Code against `testing/dumps`. Build `heapai` first:

  ```bash
  cargo build --release -p heapai
  ```

- CI lives in `.github/workflows/`:
  - `ci.yml`: the gates;
  - `review.yml`: the advisory ponytail review, which needs a `CLAUDE_CODE_OAUTH_TOKEN` or `ANTHROPIC_API_KEY` secret, otherwise it skips.

  Every action is pinned to a commit SHA. Dependabot opens weekly grouped updates.
