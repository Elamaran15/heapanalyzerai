# UI redesign: audit and design (2026-11-27)

Inputs: `docs/research/2026-11-27-ui-market-study.md` (market study), a walk of every screen in the mock
(`desktop-ui-mock`, `/` and `/?mock=worst`, 1280x800 and 800x600, light and dark), and the end-to-end report
`testing/results/e2e-2026-11-27.md` (items B5, B6, B9 to B13 and its "Confusing for a common user" list).

Visual direction: keep the existing identity (tokens, type, panels). The audit shows the problems are wording,
hierarchy and layout, not the look; a new visual language would cost every screen and fix none of them.
Information architecture stays: Story, Threads, Code, Memory, Findings, AI, side panel, status bar.

## 1. Audit, ranked by harm to someone chasing an OutOfMemoryError

| # | Screen | Problem | Source | Harm |
|---|---|---|---|---|
| 1 | Threads, Code | "Show in backtrace" (from a finding) and selecting a frame in Code land on a frame inside a **collapsed** library group: the target is invisible, and in Code the tab stop falls back to the first row. | B5, audit | Breaks the main path from finding to code. |
| 2 | Threads, Code | Fold label "Thread pool plumbing" on 22 frames of H2 query code: one `java.lang.Thread` frame at the bottom names the whole group. | B5 | Tells the user the wrong place to look. |
| 3 | Story (on-demand dump) | Headline names `ClassLoaders$AppClassLoader` as "the biggest holder"; the real leak comes second. A class loader holds every static field, so it is never the answer. | Confusing list | Points away from the leak in the first sentence. |
| 4 | Story | "What keeps each object alive (its retained size) arrives with the next engine release." Retained sizes ship already. | B6 | Makes the user distrust the numbers next to it. |
| 5 | Threads | The expanded stack sits in a box capped at 360 px with its own scrollbar inside the page scrollbar. | B5, B12 | Long stacks read two rows at a time. |
| 6 | AI | An empty API key "connects"; the screen then only says offline mode is on. | B4, confusing list | A broken setup looks finished. |
| 7 | AI | "Neither Claude Code nor Codex was found..." gives no hint where to get them or what "sign in" means; MCP section is jargon with no Copy button. | Confusing list | Dead end for a first-time user. |
| 8 | All, 800 px | Title bar buttons squeeze the file name to "sho... .\"; status bar is cut; "Dominator tree" wraps to two lines; "512.0 MB" wraps in Findings; side-panel frame rows draw outside their box (8 spill hits). | B12, audit | Hard to read on a laptop window. |
| 9 | Code | Call-stack names break mid-word ("ArchiveD / ownloader") and line numbers split ("LeakLab.java:19" / "2"). | B12 | Frame names unreadable. |
| 10 | Code | A JDK class is explained as "likely generated code (for example a protobuf Builder)"; the class name is printed twice. | B11 | Wrong explanation. |
| 11 | Side panel | "No crash stack in this dump." on a dump taken on demand reads as an error. | Confusing list | Alarms for a normal case. |
| 12 | Status bar, Memory, Findings | "Source: 1 files"; captured time 0 shows 1970; numbers follow the system locale ("1,63,661") in some places and en-US in others; "470 classes" does not say only classes with instances are counted. | B9 | Small trust losses. |
| 13 | Findings, Threads | Wording: "Route 50 of 50", "Own size", "Running Net.accept (no rule matched)". | Confusing list | Jargon. |
| 14 | Memory side panel | "Biggest classes" rows do nothing on click. | B13 | Dead end. |
| 15 | Values / inspector | Long collections page 50 at a time (12,000 elements = 240 clicks). | B13 | Slow. |
| 16 | Keyboard | Side-panel buttons and List / Flow map toggle use the 0.67 px browser ring; everything else 2 px. | B13 | Focus hard to see. |

Audit notes that showed nothing to fix: no page-level horizontal scroll at any size; no tiled selects; the
Findings, Memory, Code and Threads views have no spill at 1280.

## 2. Design per screen

### Threads (call tree) and Code (call stack)
- **Problem:** items 1, 2, 5, 9.
- **Change:** on arrival at a frame, open the fold that holds it (both views). Fold label goes by the rule that
  matches the most frames, and only when at least half the frames match; otherwise "Library code". "Thread pool
  plumbing" becomes "Thread pool". The call tree grows with the page up to 70 % of the window height instead
  of 360 px. In the Code call stack, names break only at dots and `File.java:NN` never breaks.
- **Sketch:**
  ```
  v 22 library frames: Library code        <- opened because the target is inside
      org.h2.expression.function.StringFunction2.getValue   <- focused, scrolled to top
  ```

### Story
- **Problem:** items 3, 4.
- **Change:** the on-demand headline skips class loaders and names the next holder. The memory note reads
  "Shallow sizes: the memory each class's objects take themselves. What they keep alive is in Memory >
  Dominator tree." with both terms linked to the glossary.

### Side panel
- **Problem:** items 8, 11, 14.
- **Change:** "No thread ran out of memory: this dump was taken on demand." Frame rows clip their own text.
  Memory's "Biggest classes" rows become buttons that filter the Classes table to that class.

### AI
- **Problem:** items 6, 7.
- **Change:** Connect is refused with "Paste your API key." when the key is empty (Ollama needs none). The
  not-found note says where each tool comes from and what signing in means (run it once in a terminal and log
  in). The developer section is titled "Use your own AI agent (MCP)", says in one sentence what it does, and
  the command has a Copy button (the Welcome screen's copy line, reused).
  ```
  > Use your own AI agent (MCP)
    Lets an agent you already use (for example Claude Code) ask this app read-only questions.
    Command  heapai mcp --allow-dir <folder>   [copy]
  ```

### Title bar and status bar (all screens, narrow windows)
- **Problem:** item 8.
- **Change:** below 1000 px the title-bar buttons show icon only (label kept as accessible name and tooltip)
  and the brand shows only the logo, so the file name has room. Status items may shrink with an ellipsis
  instead of being cut at the window edge.
- Refresh (B13) ends with a short status in the title bar for a few seconds: "Source re-read: 18 files (was 1)"
  or "Source re-read: no change (18 files)", so a refresh that changed nothing still answers.

### Memory and Findings toolbars
- **Problem:** item 8 ("Dominator tree" wraps, "512.0 MB" wraps).
- **Change:** segmented buttons and numeric cells do not wrap; the bar wraps between controls. Below the width
  the Findings table needs, it scrolls sideways inside the view (sizes stay on one line). The header says
  "N classes with objects". Below 900 px the status bar drops "Nothing has left this computer" (the Offline
  badge stays).

### Wording and numbers (all screens)
- **Problem:** items 10, 12, 13.
- **Change:** one rule for counts: en-US grouping everywhere. "1 file". Captured time 0 shows "Unknown".
  JDK classes: "Part of the Java runtime, so it is not in your source folder." Other classes: "Not in your
  source folder: a library, or code generated at build time." Class name printed once. "Route 50 of 50: A -> B"
  becomes "Held through A -> B (50 of 50 sampled objects)". "Own size" becomes "Size". "(no rule matched)" is
  dropped from the activity line.

### Inspector and values
- **Problem:** item 15. **Change:** page 200 at a time.

### Keyboard
- **Problem:** item 16. **Change:** one low-specificity 2 px focus ring for every focusable element that has
  none of its own.

## 3. Not changed, and why
- B10 (identical finding titles and dominator rows): needs the engine to put the thread or field name in the
  title; UI cannot invent it.
- Classes table rows opening the instances of a class (B13): needs a new engine command (instances by class).
- "MB" meaning MiB: kept, as in the JDK tools and MAT; switching units is a product decision.
- The OOM Story "why" (what filled the heap when it is not the crash local): needs an engine rule that ties the
  biggest holders to the crash; a separate design.
- Engine bugs B1, B3, B7 (name matching), B8, B14: out of scope, handled separately.
