# C: findings list, finding detail, retention graph, dominator tree — design

**Date:** 2026-11-06. **Covers:** FR-VIEW-02, 03, 04, 05 (roadmap row C). **Depends on:** A (retention IPC), B (`findings` IPC), D (masking). I (`code_anchor`, PR #9) is optional: the Code tab falls back to today's "Show in Code" until it lands.

## Where it lives
- New activity **Findings** (`Ctrl+5`, glyph ⚑) → tab kind `findings` → view `findings`. Activity order: Story, Threads, Code, Memory, Findings, AI. Existing `Ctrl+1…4` unchanged; AI moves to `Ctrl+6` only if it had a shortcut.
- A finding opens as its own editor tab, kind `finding`, id `finding:<id>`, title = the severity plus a short title.
- Memory view gains a two-way switch, **Classes | Dominator tree**, kept in the existing `HistogramView` header row.
- Files: `src/features/findings/` (`FindingsView.tsx`, `FindingDetail.tsx`, `RetentionGraph.tsx`, `RetentionTable.tsx`, `findings.css`, tests), `src/features/memory/DominatorTree.tsx`. Shared files (`App.tsx`, `ActivityBar.tsx`, `state/workspace.ts`, `ipc/queries.ts`, `dev/mockIpc.ts`) get **appended** lines only.

## FR-VIEW-02 Findings list
A table with these columns: severity (an icon plus a word, never colour alone), title (`title_plain`), detector, retained size, **assessment** ("Not assessed" until E lands) and **status**. Status is Open or Dismissed, kept per dump in local prefs: no engine write, since MCP write tools are v1.1. Sort by severity (the default), size or title. Filter by severity chips and a text box. Below the table, a line reports any detector run that did not finish ("2 detectors did not finish: …"). Empty state: "No leaks found by the N detectors that ran."

## FR-VIEW-03 Finding detail tabs
`role="tablist"` sub-tabs, as follows:
- **Story:** the plain title, with the expert title under a "Technical" disclosure, the severity, the retained size and the share of the heap.
- **Evidence:** every citation as a row.
  - Object: opens the inspector.
  - Class: opens Memory filtered to it.
  - Frame: opens the frame in Code.
  - Thread: opens the thread.
  - Field: shows static or instance.
  - Count: a label and a number.
- **Code:** the frame citations as "Show in Code" links. With no frame citation, "This finding has no code location."
- **Retention:** the retention graph for the first object citation (see FR-VIEW-04). With no object citation, "No single object to trace."
- **Values:** the object citations as "Inspect" buttons, which open the existing inspector. Masking and audited reveal come from D unchanged. No values are rendered here.
- **Fix:** the summary, the numbered steps, and the before/after Java in read-only `<pre>` blocks. These are static text we wrote.

All dump-derived text goes through `visibleText`. Nothing is rendered as HTML.

## FR-VIEW-04 Retention graph
- **Data:** `retention_paths(objectId, maxPaths = 5)`. The paths merge into a graph by object id: roots on the left, the target on the right.
- **Rendering:** SVG with the existing dagre helper, laid out left to right. Nodes show the simple class name and the retained size. Edges are labelled with the field name.
- **Collapsing:** paths after the first collapse to "+N more paths". Clicking it expands them.
- **Keyboard:** arrows move along edges, Enter selects. Selecting a node shows **"Explain this hop"** text built from structure only: "`HashMap.table` holds `Node[]` (12 MB retained). Removing this reference would free it unless another path also holds it."
- **Table alternative:** the same hops as a table (#, class, field, retained). A toggle switches between graph and table.
- **Special cases:** `weak_only` gets a note ("Only weak or soft references keep this alive"), `truncated` gets a note, and no paths gets "No path to a GC root".

## FR-VIEW-05 Dominator tree
A virtualised `role="treegrid"` with these columns: class, kind, shallow, retained, and % of heap. It is lazy: `dominators(parent, offset, 200)` runs on expand, with a "Load more" row at 200. The keyboard follows the treegrid pattern: Up and Down move, Right expands, Left collapses or goes to the parent, Enter opens the inspector.

## Tests
- vitest:
  - merging paths into a graph (dedupe, more-paths collapse);
  - sorting and filtering the findings list;
  - treegrid keyboard (expand, collapse, load more);
  - explain-hop text.
- e2e (mock):
  - open Findings, sort, open a finding, walk the tabs, open the retention graph and the table alternative;
  - dominator tree expand and keyboard;
  - axe on the findings list, the detail and the dominator tree, in both themes.

## Not in C
AI assessments (E), finding status sync to MCP, treemap/sunburst (FR-VIEW-06, GA), and code anchors before #9 merges.
