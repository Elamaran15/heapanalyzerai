# Phase 1: App Works on a Real Dump — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the confirmed UI defects and let the user see real values per frame (locals, inspector, next to code), with a clear AI connection screen.

**Architecture:** One value summariser (`describeValue`) and one lazy `ValueTree` component feed the locals table, the inspector and a new Code-view panel. Thread labels gain `#serial`. The AI screen is rebuilt around a single "where may facts go" question plus a computed status line. A dev-only `?mock=worst` fixture drives an e2e regression check.

**Tech Stack:** React 19 + TypeScript, TanStack Query, Tailwind 4 + tokens CSS, Monaco, lucide-react; Rust (`heap-core`) for one detector string; vitest, Playwright + axe.

**Spec:** `docs/superpowers/specs/2026-11-22-phase1-app-works-design.md`

## Global Constraints
- CLAUDE.md hard rules apply: heap text is untrusted (render as text, never HTML); masked values stay masked (use `ui/Masked.tsx`); no company names or production data from private sources in code, tests or docs.
- No new dependencies.
- Copy is sentence case, plain words; thread labels are exactly `name #serial`.
- Values: lazy loading, 50 fields per page; text previews as the engine sends them (already capped).
- All work on branch `fix/real-dump-ui`; `pnpm build`, `pnpm test`, Playwright (incl. axe, both themes) and `node scripts/check-licenses.mjs` pass before the PR; `cargo test -p heap-core` for Task 2.

## Review Focus
- A masked value (password, token) must never appear in the end-of-line code hint or any summary — only the `Masked` chip. (Task 7 test)
- An object reachable from itself or from an ancestor row (cycles) must not expand forever — row shows "shown above". (Task 4 test)
- A collection with thousands of fields/elements must page ("Load more"), not render all. (Task 4 test)
- `null` and primitive fields render as plain values with no expand control. (Task 4 test)
- At 1366×768 and with the side panel narrow, the worst-case mock shows no text spilling out of its box and no tiled select. (Task 1 e2e)

---

### Task 1: Layout fixes and the worst-case regression check

Restores the already-written fixes (D1 select chevron, D2 side-panel toggle, D6 call-stack spill) and pins them.

**Files:**
- Modify: `src/styles.css` (select repeat rule; `.cs-*` classes), `src/shell/ActivityBar.tsx` (toggle button), `src/shell/shell.css` (`.shell-activity-end`), `src/App.tsx` (`sideOpen`, `onResize`), `src/features/code/CallStackPane.tsx` (`cs-name/cs-class/cs-method/cs-where` + `title`)
- Keep: `src/dev/worst.ts`, `src/dev/mockIpc.ts` (`?mock=worst`)
- Create: `e2e/worst.spec.ts`, `e2e/scan.ts` (the break detector as a reusable `page.evaluate` helper)
- Test: `src/shell/ActivityBar.test.tsx`

**Interfaces:**
- Produces: `ActivityBar` props `sideOpen?: boolean; onToggleSide?: () => void`; `scanBreaks(page): Promise<{ spill: string[]; tiledSelect: string[] }>` in `e2e/scan.ts`.

- [ ] **Step 1: Write failing tests.** `ActivityBar.test.tsx`: `it("shows a side panel toggle that reports its state")` renders with `sideOpen={false}`, expects a button named "Show side panel" with `aria-pressed="false"`, clicking calls `onToggleSide`. `e2e/worst.spec.ts`: `test("worst-case data: no spill, no tiled selects")` at viewport 1366×768 visits `/?mock=worst`, for each view (Ctrl+1..5) runs `scanBreaks` and expects `spill` and `tiledSelect` to equal `[]`; `test("collapsed side panel comes back from the activity bar")` presses Ctrl+B, clicks "Show side panel", expects the side panel visible.
- [ ] **Step 2: Run** `pnpm vitest run src/shell/ActivityBar.test.tsx` and `npx playwright test e2e/worst.spec.ts` — expect the e2e spill/tile test to FAIL only where Task 2/3 fixes are pending (note which views), the toggle tests PASS (fix already in tree).
- [ ] **Step 3: Fix any remaining spill the e2e reports in files owned by this task** (call stack, activity bar, selects).
- [ ] **Step 4: Run** the two commands again; expect PASS except views owned by Tasks 2–3 (mark those `test.fixme` with the task number until they land).
- [ ] **Step 5: Commit** `fix(ui): select chevrons, side panel toggle, call stack overflow; worst-case e2e`.

### Task 2: Readable text — story steps, counts, tooltips

**Files:**
- Modify: `src/features/story/story.css` (`.steps li { overflow-wrap: anywhere }`), `crates/heap-core/src/detect/rules.rs:823` (grouped count), `src/features/threads/ThreadRow.tsx:57,59` and `src/features/threads/CallTree.tsx:140` (`title` with the full text), `src/App.tsx` FrameList (`title` already full name)
- Test: `crates/heap-core/src/detect/tests.rs`, `src/features/threads/ThreadRow.test.tsx` (create if absent)

**Interfaces:**
- Produces: `pub(crate) fn grouped(n: u64) -> String` in `crates/heap-core/src/detect/rules.rs` (`12345678` → `"12,345,678"`).

- [ ] **Step 1: Failing tests.** Rust: `fn duplicate_count_is_grouped()` asserts `grouped(12_345_678) == "12,345,678"`, `grouped(999) == "999"`, `grouped(0) == "0"`. Vitest: thread title span has `title` equal to the full thread name for a 90-char name.
- [ ] **Step 2: Run** `cargo test -p heap-core duplicate_count_is_grouped` and the vitest file — FAIL.
- [ ] **Step 3: Implement** `grouped` and use it for every count interpolated into detector titles in `rules.rs` (grep `{dups}` and other bare integer interpolations); add the `title` attributes and the CSS.
- [ ] **Step 4: Run** `cargo test -p heap-core` and `pnpm test` — PASS; remove the Task 2 `fixme` in `e2e/worst.spec.ts` and run it — PASS for story.
- [ ] **Step 5: Commit** `fix: grouped counts in findings, wrap long frame names, tooltips on cut names`.

### Task 3: Thread identity (`name #serial`) and an honest side panel

**Files:**
- Create: `src/features/threads/threadLabel.ts`
- Modify: `src/App.tsx` (thread list rows, `sideTitle`, FrameList title), `src/features/code/CallStackPane.tsx:26`, `src/features/threads/ThreadRow.tsx` (title)
- Test: `src/features/threads/threadLabel.test.ts`, `e2e/worst.spec.ts`

**Interfaces:**
- Produces: `threadLabel(t: { name: string; serial: number }): string` → `` `${visibleText(name).text} #${serial}` ``.

- [ ] **Step 1: Failing tests.** `threadLabel({ name: "main", serial: 1 }) === "main #1"`; a hostile name is cleaned by `visibleText`. e2e: on `/?mock=worst` story view the side panel heading reads `Crash thread: main #1`; Code view heading reads `Call stack · main #1`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement** and use `threadLabel` in every place that renders a thread name (grep `t.name`, `thread.name`, `safe(thread.name)`). Side panel title in story/findings/finding/AI/glossary views becomes `Crash thread: ${threadLabel(...)}`.
- [ ] **Step 4: Run** `pnpm test` and `npx playwright test` — PASS (update existing e2e expectations that match on bare thread names to the new label).
- [ ] **Step 5: Commit** `fix(ui): label threads as name #serial; side panel names the crash thread`.

### Task 4: `describeValue` and `ValueTree`

**Files:**
- Create: `src/features/values/describe.ts`, `src/features/values/ValueTree.tsx`, `src/features/values/values.css`
- Test: `src/features/values/describe.test.ts`, `src/features/values/ValueTree.test.tsx`

**Interfaces:**
- Consumes: `api.objectSummary(ids)`, `api.objectFields(id, offset, limit)`, `Masked`, `visibleText`.
- Produces:
  - `shortType(className: string): string` — last segment, generics/`$$Lambda…` hash cut: `"com.example.app.Order"` → `"Order"`, `"a.b.Scope$$Lambda$2048+0x00000008"` → `"Scope$$Lambda"`.
  - `describeValue(s: ObjectSummary, scalars?: FieldView[]): { text: string; masked: boolean }` — rules in order: preview → quoted text (masked flag carried); `primitive_array`/`object_array` → `` `${shortType}[${length.toLocaleString()}]` ``; boxed `java.lang.(Integer|Long|Short|Byte|Double|Float|Boolean|Character)` → its `value` field from `scalars`; enum-like (has `name` + `ordinal` in `scalars`) → the `name` field's preview; known collections (`java.util.(ArrayList|LinkedList|HashMap|LinkedHashMap|HashSet|LinkedHashSet|TreeMap|ConcurrentHashMap|ArrayDeque)`) → `` `${shortType}[${size}]` `` from `size`/`baseCount`; otherwise `shortType`.
  - `<ValueTree dump: string; id: number; ancestors?: number[] />` — rows: name, short type (full in `title`), value cell. Ref rows get a toggle (`aria-expanded`) and an "Open in inspector" icon button calling `inspect(id)`; expanded rows render a nested `ValueTree` with `ancestors=[...ancestors, id]`; a ref already in `ancestors` shows "shown above" with no toggle. Pages of 50 with a "Load more" button. One `objectSummary` call per page for its ref ids; for refs whose class is boxed/enum/collection, one `objectFields(ref, 0, 8)` call to get scalars.
  - `<ValueCell value: FieldView["value"]; ownerId: number; name: string; summary?: ObjectSummary; scalars?: FieldView[] />` — primitive → text; null → `null` (dim); ref → `describeValue`, masked via `Masked`.

- [ ] **Step 1: Failing tests** (`describe.test.ts`): `shortType` cases above; String preview → `{ text: "\"a8c6…\"", masked: false }`; masked preview → `masked: true`; `Long` with scalar `value=4242` → `"4242"`; enum with `name` preview `ROUTE_PLANNING` → that text; `ArrayList` with `size=5` → `"ArrayList[5]"`; `byte[]` length 36 → `"byte[36]"`; unknown class → short type. `ValueTree.test.tsx` with mocked `api`: renders 3 rows for 3 fields; null row has no toggle; expanding a ref loads its fields once; a self-referencing object shows "shown above"; 120 fields render 50 rows and a "Load more" button that loads 50 more.
- [ ] **Step 2: Run** `pnpm vitest run src/features/values` — FAIL.
- [ ] **Step 3: Implement** both files following the Interfaces block; styles in `values.css` (indent 14 px per depth, monospace values, `overflow-wrap: anywhere` on values, `min-width: 0` on cells).
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5: Commit** `feat(ui): value summaries and an expandable value tree`.

### Task 5: Values in the thread view's locals

**Files:**
- Modify: `src/features/threads/LocalsTable.tsx`, `src/features/threads/threads.css`
- Test: `src/features/threads/LocalsTable.test.tsx`

**Interfaces:**
- Consumes: `ValueTree`, `ValueCell`, `describeValue`, `shortType`; `LocalRef.preview`.
- Produces: `LocalsTable({ locals, mode, dump })` — new required `dump` prop (update the caller in `CallTree.tsx`).

- [ ] **Step 1: Failing tests.** Columns are Value, Type, Own size, Actions (object id moves into the row's tooltip and the Actions "Inspect 0x…" label stays for e2e); a String local shows its quoted preview; a masked preview shows the masked chip; clicking a row's toggle reveals its fields via `ValueTree`. Plain mode lists up to 3 values instead of only a count.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `pnpm test` and `npx playwright test e2e/threads.spec.ts e2e/a11y.spec.ts` — PASS (update selectors that relied on the old first column).
- [ ] **Step 5: Commit** `feat(ui): locals show their values and expand in place`.

### Task 6: Inspector: Back/Forward, width, value tree

**Files:**
- Modify: `src/features/inspector/ObjectInspector.tsx`, `src/styles.css` (`.insp` width `clamp(26rem, 32vw, 40rem)`, `overflow-x: hidden`)
- Test: `src/features/inspector/ObjectInspector.test.tsx` (create if absent), `e2e/threads.spec.ts`

**Interfaces:**
- Consumes: `useSelection` (`past`, `future`, `back`, `forward`), `ValueTree`, `shortType`.

- [ ] **Step 1: Failing tests.** Header has "Back" and "Forward" icon buttons, disabled when `past`/`future` are empty; after inspecting A then a field B, Back returns to A; class name shows `shortType` with full name in `title`; fields render through `ValueTree` (a `Long` field shows `4242`, not `@0x…`).
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement** (keep `Escape` closing and focus restore; keep preview + `Masked` + "Load more" behaviour via `ValueTree`).
- [ ] **Step 4: Run** `pnpm test`; `npx playwright test e2e/threads.spec.ts e2e/privacy.spec.ts e2e/a11y.spec.ts` — PASS.
- [ ] **Step 5: Commit** `feat(ui): inspector with back and forward, readable values`.

### Task 7: Values next to the code

**Files:**
- Create: `src/features/code/FrameValues.tsx`, `src/features/code/frameHint.ts`
- Modify: `src/features/code/CodeView.tsx` (render `FrameValues` under `CallStackPane`; add an `after` decoration on the frame line), `src/features/code/decorations.ts` if the decoration helper lives there
- Test: `src/features/code/frameHint.test.ts`, `e2e/code-sync.spec.ts`

**Interfaces:**
- Consumes: `FrameView.locals_detail: LocalRef[]`, `ValueTree`, `describeValue`, `shortType`.
- Produces: `frameHint(locals: LocalRef[]): string` — `"holds " + items.join(", ")`, item = short type, plus `= "<preview cut to 24 chars>"` only when the preview exists and `masked === false`; at most 4 items then `+N more`; empty list → `""`.

- [ ] **Step 1: Failing tests.** `frameHint` with an Order, an unmasked String `"batch-0000-1111-2222-333344445555"`, a masked String, an ArrayList, a Long and a lambda → `holds Order, String = "batch-0000-1111-2222-33…", String, ArrayList +2 more`; masked text never appears. e2e (`?mock=worst`, Code view, frame `processEvents` selected): a "Values in this frame" region lists 5 locals and expanding Order shows `sourceQueue`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement** (`FrameValues` collapsible panel with its own scroll; decoration text set with Monaco `after.content`, which renders text, never HTML).
- [ ] **Step 4: Run** `pnpm test`; `npx playwright test e2e/code-sync.spec.ts e2e/a11y.spec.ts` — PASS.
- [ ] **Step 5: Commit** `feat(ui): frame values beside the code`.

### Task 8: AI connection screen

**Files:**
- Create: `src/features/ai/aiStatus.ts`, `src/features/ai/WhereFactsGo.tsx`
- Modify: `src/shell/AiPanel.tsx`, `src/features/ai/AiConnections.tsx`, `src/features/ai/ai.css`, `e2e/ai.spec.ts`
- Test: `src/features/ai/aiStatus.test.ts`, `src/shell/AiPanel.test.tsx`

**Interfaces:**
- Consumes: `useAiStatus()` (active `Connection | null`), `useAiConfig()`, `api.privacyStatus()` (`offline`), `api.aiDetect()`, `api.aiProbe(id)`.
- Produces:
  - `aiStatusLine(i: { active: Connection | null; offline: boolean; cliFound: boolean }): { tone: "off" | "warn" | "ready"; text: string }` — exact texts: no active → `off` "AI is off. Nothing leaves this computer."; offline and active is not local → `warn` "Offline mode is on, so AI cannot send anything. Turn it off in the status bar to use {label}."; active is Claude Code/Codex and `!cliFound` → `warn` "{label} is not installed on this computer."; `active.tier == null` → `warn` "{label} has not been tested yet. Press Test."; tier not compatible → `warn` "{label} answered, but cannot run reviews ({tier text})."; else `ready` "Ready: {label}, tested."
  - `WhereFactsGo` — a radiogroup with three cards: "Nowhere" (AI off), "Stay on this computer" (Local model; Your own agent over MCP), "A cloud provider" (API key; Claude Code or Codex subscription). Picking a card shows only that card's options; options open the existing `ConnectionForm`/MCP/CLI sections.
  - Saved connections render as cards: label, where data goes, status text, buttons Test (calls `aiProbe`), Edit, Remove, and "Use this" (sets active).
- [ ] **Step 1: Failing tests** for every `aiStatusLine` branch above with exact strings; `AiPanel.test.tsx`: with an active CLI connection, `offline=true`, no CLI detected, the heading shows the offline warning (never "Connected"); the three cards render as radios named as above.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement**; keep the review/budget/chat blocks shown only when the status tone is `ready`; keep every existing egress/consent dialog untouched.
- [ ] **Step 4: Run** `pnpm test`; update and run `npx playwright test e2e/ai.spec.ts e2e/a11y.spec.ts` — PASS.
- [ ] **Step 5: Commit** `feat(ui): AI screen asks where facts may go and shows an honest status`.

### Task 9: Real-app check with LeakLab dumps

**Files:** none unless a defect is found (then a failing test first, in the owning area).

- [ ] **Step 1:** Build with `powershell -ExecutionPolicy Bypass -File scripts\package.ps1`.
- [ ] **Step 2:** With the founder's permission, install the per-user build and drive it with screen control: open `testing/dumps/s-download-oom.hprof` without sources; walk Story, Threads (expand, locals values), inspector Back, Code, Findings, AI; then add `testing/fixtures/java` with "Connect source folder" and check that the Code view shows the file, the frame values panel and the end-of-line hint (defect "sources added later").
- [ ] **Step 3:** Record each step's result in the PR description; any defect gets a reproduction test and a fix before continuing.

### Task 10: Full verification and PR

- [ ] **Step 1: Run** `pnpm build`, `pnpm test`, `npx playwright test`, `node scripts/check-licenses.mjs`, `cargo test -p heap-core` — all pass.
- [ ] **Step 2:** Use superpowers:verification-before-completion, then superpowers:requesting-code-review on the whole branch.
- [ ] **Step 3:** Commit any review fixes; push; open the PR with `--body-file`; bind it.
