# Phase 1: the app works on a real dump — design

Date: 2026-11-22. Source: the founder's test of a multi-GB production dump on the office laptop, a
reproduction pass on `main` with a worst-case mock (`?mock=worst`), and an independent review (Opus). No production
names or data appear in this repo.

## Goal
Follow the main thread and other threads frame by frame and **see the actual values** held, also next to the
source code, in an app whose controls all work at laptop sizes with real-world names.

## Confirmed defects (reproduced, root cause known)
| # | Defect | Root cause |
|---|---|---|
| D1 | Dropdown chevron tiles over the text | The field rule's `background` shorthand resets `background-repeat` (computed `repeat`) |
| D2 | Collapsed side panel cannot be reopened | No visible control; only Ctrl+B |
| D3 | Inspector cuts values off; no Back | 384 px drawer, 962 px content (full type names); history only via Alt+Left |
| D4 | Locals show no values | `LocalsTable` never renders `LocalRef.preview`; nothing expands |
| D5 | References show `@0x…` | Boxed numbers, enums and collections are not summarised |
| D6 | Code-view call stack text overlaps | Class and method spans cannot shrink (403 px in 105 px) |
| D7 | Story steps overflow | Generated lambda names have no break opportunity |
| D8 | Counts like "12345678 duplicate…" | Detector formats counts without grouping (`detect/rules.rs:823`) |
| D9 | Cut names with no way to read them | Thread names, frame names, summaries lack `title` |
| D10 | Side panel shows the crash thread whatever is selected, titled "Call stack" | `App.tsx` passes `report.crash_site.frames` for every non-thread view |
| D11 | Two threads can share a name (`main`) | Names are shown without the thread serial |
| D12 | AI says "Connected" when it cannot work | The heading reflects "a connection is saved", not "checked", offline mode or a missing CLI |

Not reproduced: sources added later "give no code flow" (works in the mock; backend reads sources per call). Phase 1
retests it on the real app with exact steps before any change.

## Design
1. **Values everywhere, one component.** `ValueTree` renders an object's fields: name, type (short), value. Values
   are summarised in one place (`describeValue`): quoted text from the engine preview (masked text stays masked via
   `Masked`), boxed numbers, enum names, `ArrayList[5]`, `HashMap[1,284]`, `byte[36]`. Any reference row expands in
   place (lazy, 50 fields per page, "Load more"); a row whose object already appears above it shows "shown above"
   instead of recursing. Used in:
   - the thread view's locals table (new Value column; each local expands),
   - the inspector (fields table replaced; Back/Forward buttons; wider; type names shortened with full name in a
     tooltip),
   - the Code view: a "Values in this frame" panel under the call stack for the selected frame, and an end-of-line
     hint on the frame's source line listing what the frame holds (class names and non-masked short values only).
2. **Thread identity.** Every thread label is `name #serial`. The side panel in story/findings/AI views is titled
   "Crash thread: name #serial".
3. **Layout robustness.** D1, D2, D6, D7, D9 fixed in CSS/markup; a visible side-panel toggle at the bottom of the
   activity bar. The worst-case mock stays as a dev-only regression fixture with an e2e "no spill" check.
4. **AI screen.** One question first: *Where may facts from the dump go?* — **Nowhere** (AI off), **Stay on this
   computer** (local model; your own agent over MCP), **A cloud provider** (API key; Claude Code or Codex
   subscription). Below it, one card per saved connection: what it is, where data goes, its checked status and a
   **Test** button. The status line is computed from saved + checked + offline + CLI found, and only says "Ready"
   after a successful check.

## Out of scope (Phase 2/3)
Engine-side value summaries, confidence, accumulation-point suspects, thread memory, who-blocks-whom, `org.*` app
packages, MAT validation.
