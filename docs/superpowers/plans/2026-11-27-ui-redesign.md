# UI redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the wording, hierarchy and layout problems ranked in the UI audit, without changing the app's structure.

**Architecture:** Small changes in existing components; pure helpers get unit tests (vitest), layout gets the
existing Playwright spill scan. Two engine strings (fold label rule, activity line) change in
`crates/heap-core/src/threads.rs` and its dev mirror `apps/desktop/src/dev/model/*.ts`.

**Tech Stack:** React 19, Tailwind 4, vitest, Playwright; Rust for the two engine strings.

**Spec:** `docs/superpowers/specs/2026-11-27-ui-redesign-design.md`

## Global Constraints
- Heap content goes through `visibleText`; never rendered as HTML.
- No new dependencies. Counts use `toLocaleString("en-US")`.
- Copy: sentence case, plain verbs, no "plumbing", no "(no rule matched)".
- Never run vitest and cargo at the same time; nothing else on port 1420 before Playwright.

## Review Focus
- A frame index that is in no fold (app frame) must still be found and focused on arrival: CallTree test.
- A dump with only class loaders in the top dominator rows: headline falls back to the generic sentence.
- An Ollama connection with an empty key must still connect: AiSetup test.
- Captured time missing (0) vs a real time: Welcome card test.
- Fold with no rule matches: "Library code" (engine + mock tests).

---

### Task 1: Open the fold that holds the target frame (Threads and Code)
**Files:** `apps/desktop/src/features/threads/rows.ts`, `CallTree.tsx`, `features/code/CallStackPane.tsx`; tests `rows.test.ts`, `CallTree.backtrace.test.tsx`.
**Produces:** `foldKeyOf(stack: ThreadStack, frame: number): string | null` in `rows.ts`.
- [ ] Test: `foldKeyOf` returns `"fold:5"` for a frame inside fold {start:5,end:6}, `null` for an app frame.
- [ ] Test: CallTree with `initialOpen` inside a fold renders that frame's treeitem.
- [ ] Implement; CallTree seeds `openFolds` with it; CallStackPane adds the fold of `current` when `current` changes.
- [ ] Tree height cap 360 px -> `min(total, 70vh)` via `maxHeight`.
- [ ] Commit.

### Task 2: Fold label by majority; activity line without "(no rule matched)"
**Files:** `crates/heap-core/src/threads.rs`, `apps/desktop/src/dev/model/frames.ts`, `activity.ts` and their tests; label "Thread pool plumbing" -> "Thread pool" everywhere.
- [ ] Test (Rust + TS): fold of 21 `org.h2.*` frames + `java.lang.Thread` -> "Library code"; fold of `ThreadPoolExecutor`, `ThreadPoolExecutor$Worker`, `Thread` -> "Thread pool".
- [ ] Implement: pick the rule with the most matching frames (ties: rule order); use it only if matches * 2 >= frames.
- [ ] Unknown activity: `Running X`.
- [ ] `cargo test -p heap-core`, then vitest. Commit.

### Task 3: Story headline and memory note
**Files:** `features/story/headline.ts` (+test), `StoryView.tsx`, `MemoryGlance.tsx`.
**Produces:** `pickHolder<T extends { class_name: string }>(rows: T[]): T | undefined` skipping names ending in `ClassLoader` (after `$` or `.`).
- [ ] Test `pickHolder`; StoryView fetches 10 rows and uses it.
- [ ] MemoryGlance note: shallow sizes explained; retained -> Memory > Dominator tree. Commit.

### Task 4: AI setup
**Files:** `features/ai/AiSetup.tsx`, `shell/Welcome.tsx` (export `CopyLine`), test `AiSetup.test.tsx`.
- [ ] Test: Connect with empty key shows "Paste your API key." and does not call `aiSaveConnection`; local form saves without key.
- [ ] Not-found note and MCP section copy per spec; Copy button via `CopyLine`. Commit.

### Task 5: Narrow windows and focus
**Files:** `shell/shell.css`, `styles.css`, `memory.css`, `findings.css`, `App.tsx` (button labels in `<span className="btn-label">`).
- [ ] Title buttons icon-only and brand text hidden below 1000 px; status items shrink with ellipsis; `.frame-row` clips; segmented buttons and numbers nowrap; global `:where()` 2 px focus ring.
- [ ] Code call stack: `<wbr>` after dots, `.cs-where` nowrap.
- [ ] Verify: capture script spill count 0 at 800 px on all screens. Commit.

### Task 6: Wording and numbers
**Files:** `features/code/EmptySource.tsx` (+test), `sourceRefresh.ts` (+test), `shell/Welcome.tsx`, `features/findings/model.ts` (+test), `FindingDetail.tsx`, `LocalsTable.tsx` (+test), `HistogramView.tsx`, `App.tsx` side panel text, the remaining `toLocaleString()` calls, `ValueTree.tsx` PAGE 200, Memory side-panel rows as buttons, Refresh status.
- [ ] Tests first for each pure string; then implement. Update e2e specs that pin changed copy. Commit.

### Task 7: Verify
- [ ] `pnpm.cmd build`, `pnpm.cmd exec vitest run`, `pnpm.cmd exec playwright test` one at a time; after screenshots.
