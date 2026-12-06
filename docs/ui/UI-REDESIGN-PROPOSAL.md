# Heap-Analyzer AI: UI redesign proposal

| | |
|---|---|
| Status | **Proposal, waiting for founder approval.** No production UI file has been rewritten. |
| Scope | Desktop UI (`apps/desktop/src`). The engine (`crates/`) is out of scope; new IPC needs are listed in §11 so the engine work can be planned. |
| Inputs | `docs/04-PRD.md` v0.2 (§4, §5 J4/J5/J6/J12, §6.4–6.6, §8, §9), `docs/03-ARCHITECTURE-TECH-STACK.md` v2 §2.4, current UI source, `crates/heap-core/src/lib.rs` (read only). |
| Mockup | `docs/ui/mockup/index.html`: static HTML/CSS/JS, no build, no network. Serve the folder with any static server and open `#story`, `#threads`, `#threads-open`, `#flow`, `#code`, `#palette`; add `?theme=light` and `?mode=plain`. |
| Screens | `docs/ui/screens/current-*.png` (audit), `docs/ui/screens/mock-*.png` (proposal, dark and light). |
| Dev fixture | `apps/desktop/src/dev/mockIpc.ts`, loaded by `main.tsx` only when `import.meta.env.DEV` and no Tauri runtime. `pnpm dev`, then http://localhost:1420 (`?mock=empty` for the welcome screen, `?mock=nosources` for the no-source state). |

---

## 1. What we are solving

The founder's words: the UI "is not proper". It should look **advanced, AI-native and user friendly, themed like a real
code IDE**, and **every thread's code flow must be easy to understand and expandable when needed.**

My reading of that, which the founder can correct:

- **Outcome.** In under a minute a person can say what each thread was doing, which one died, on which line of their
  code, and what was holding the memory. Developers can then go as deep as they like without leaving the window.
- **Who.** All PRD personas, but the design is judged on two: Arjun (P1, developer, wants the line and the values)
  and Marco (P3, non-coder, wants a sentence he can paste into a ticket). Priya (P2, SRE) sits between them.
- **Success.** (1) A non-coder can read the Threads view aloud and be right. (2) A developer never sees a stack frame
  they did not ask for, but can see all of them in one click. (3) Nothing on screen claims more certainty than the
  engine has. (4) It feels like a tool you live in, not a web page you visit.

**Assumptions** (I could not ask; each is reversible):

1. Windows 11 is the primary platform; Segoe UI Variable and Cascadia Mono ship with it, so no font is bundled at
   first (§4.3).
2. Dark is the default for Expert, light for Plain; both are first-class.
3. Retained sizes, dominators and retention paths arrive with the next engine release. The design reserves their
   places and labels them "next engine release" until then, never with fake numbers.
4. The AI is off by default (PRD J1). Every AI surface must look good *and* make sense when AI is off.

---

## 2. Audit of the current UI

Evidence: the running UI with the dev mock at 1400×900, both themes. Screens:
`current-01-welcome-dark.png`, `current-02-overview-{dark,light}.png`, `current-02b-overview-full-dark.png`,
`current-03-code-dark.png`, `current-04-threads-dark.png`, `current-04b-threads-expanded-dark.png`,
`current-05-classes-dark.png`, `current-06-code-nosources-dark.png`.

What works and should be kept: the welcome copy and capture commands; "nothing leaves this machine" in the chrome; the
crash headline naming thread and method; bounds on IPC (`top.min(5000)`); Monaco bundled locally (no CDN).

| # | Problem | Evidence | Severity |
|---|---|---|---|
| A1 | **No IDE structure.** One fixed 224 px sidebar and full-page view swaps. No tabs, resizable panels, breadcrumbs, status bar, command palette or shortcuts. Switching views throws away context (thread selection, scroll, open frame). | all screens | High |
| A2 | **Stacks are unreadable walls.** 14–16 frames per thread, every frame the same weight. JDK and framework frames are never folded. | `current-02`, `current-04b` | High |
| A3 | **Library code is shown as "your code".** `isJdk` only knows `java/javax/jdk/sun/com.sun`, so `org.postgresql`, `org.springframework` and `org.apache.tomcat` frames are bold, like application frames. | `current-04b` | High |
| A4 | **Threads view says nothing about what a thread is doing.** Name and frame count only. The crashed thread is not marked. No grouping by pool or identical stack, no search. "Only threads running your code" silently hides the rest. | `current-04` | High |
| A5 | **Code view call stack hides the part that matters.** A fixed 384 px pane truncates the class *and* the method (`com.exam…`), keeps file:line. Not resizable. It always shows the crash stack, even after you opened a frame from another thread (stack and editor out of sync). | `current-03` | High |
| A6 | **Primary button fails contrast.** White on `#38bdf8` is **2.14:1** (dark), white on `#0284c7` is **4.10:1** (light); AA needs 4.5:1. "Open heap dump" stays the primary action after a dump is open. | `current-02` | High (WCAG) |
| A7 | **Overview is not answer-first.** After the headline comes a raw 14-frame stack and four equal stat tiles (objects, bytes, threads, file size). No "what happened", no next steps, no severity, no Plain/Expert. | `current-02b` | Medium |
| A8 | **Locals are dead ends.** "2 locals" is text; you cannot see what they are, how big they are, or their values, although the engine already decodes fields and strings. | `current-02`, `current-04b` | Medium |
| A9 | **Monaco looks like a different app.** `vs-dark` (#1e1e1e) inside a navy shell (#0b1120); the theme is read once (`useMemo` on `matchMedia`) and never follows the OS or a toggle. | `current-03` | Medium |
| A10 | **Keyboard use is poor.** Every frame is a tab stop (14+ per stack, 50+ on Overview), no arrow-key navigation, no shortcuts, no skip link. Nav items are disabled before a dump with no explanation. | Tab probe | Medium (WCAG 2.1.1, 2.4.1) |
| A11 | **Heap text reaches Markdown.** The glyph hover is `**${selected?.method}**`, rendered as Monaco Markdown. A method name comes from the dump, so dump content controls Markdown. CSP blocks remote images, but links and formatting are still injectable. | `App.tsx` `CodeView` | Medium (security) |
| A12 | **States are thin.** Errors are raw `String(e)` in a banner you cannot dismiss; loading is "Loading threads…"; there are no analysis stages (PRD J3); the no-source state is one sentence. | `current-06` | Medium |
| A13 | **Classes table will not scale.** Not virtualised, capped at 500 rows, no sorting, no package roll-up, and the filter input is styled with the `.btn` class. | `current-05` | Medium |
| A14 | **Generic dashboard look.** 10 px rounded cards everywhere, mono at 12 px for every stack, no type scale. It reads as a web dashboard, not an IDE. | all | Low |
| A15 | **IPC bypasses `api.ts`.** `App.tsx` calls `invoke("startup_request")` directly, so `api.ts` is not the single typed boundary it claims to be. | `App.tsx` | Low |

---

## 3. Design directions

All three keep the same Tauri/React stack; they differ in what the window *is*.

### Direction A: "Workbench", a faithful VS Code layout
Activity bar, explorer, editor tabs, a bottom panel holding Findings, Call stack and Locals, as in VS Code's debugger.
- **For it:** developers feel at home in seconds; Monaco fits naturally; every PRD screen has an obvious home.
- **Against it:** Marco faces an editor with a story buried in a tab. Visually it becomes "a VS Code skin", which is
  exactly the templated look the founder dislikes. Bottom panels compete with the editor on a 1366×768 laptop.

### Direction B: "Casebook", a narrative document
The incident is one long, scrollable case file. Stacks, code excerpts and graphs are inline blocks that expand in place,
like a notebook.
- **For it:** best for P2/P3; the screen *is* the exported report, so export is trivial.
- **Against it:** weak for real exploration (several files open, side-by-side stack and code, jumping between threads).
  It does not meet "themed like a real code IDE".

### Direction C (recommended): "Provenance workbench"
The IDE shell from A, whose **first tab is the incident story** from B, plus one visual language that tells you **where
every fact comes from**:

| Ink | Meaning | Example |
|---|---|---|
| Solid neutral | A fact read from the dump | "Crash site: certain", sizes, frames |
| Teal | Your code: interactive, clickable to the line | `ArchiveDownloader.readFully :88` |
| Ember (red-orange) | The crash path and hot memory | the spine from your last line to `OutOfMemoryError` |
| Amber→ember ramp | Memory magnitude, never anything else | bars, gutter badges, "512 MB" |
| Dashed violet | AI output, always with citations | "AI assessment: likely real, medium confidence" |
| Dashed outline, any ink | A guess made by a fixed rule | "Probably the variable `buffer`, matched by type" |

Plain and Expert change *density and wording*, never layout, so Marco and Arjun can sit at the same screen.

**Why C.** It is the only option that serves the founder's two asks at once (IDE feel and understandable threads) while
making "honest about uncertainty" (PRD §8.1 principle 4) visible rather than written in footnotes. The distinctive
thing is not chrome; it is that a reader can tell fact from rule from AI at a glance. That is what "AI-native but
trustworthy" should look like.

---

## 4. Design system

### 4.1 Colour tokens

Defined once as CSS custom properties on `:root[data-theme]` and mirrored into a Monaco theme. All text pairs below
were checked against every surface they sit on (chrome, panel, canvas, raised, selected): **all ≥ 4.5:1** in both themes.

| Token | Dark | Light | Use |
|---|---|---|---|
| `--chrome` | `#10161A` | `#E7EDEF` | title, activity and status bars |
| `--panel` | `#161D21` | `#F2F6F7` | side panels, call stack, AI panel |
| `--canvas` | `#1A2226` | `#FFFFFF` | editor and document surface |
| `--raised` | `#222C31` | `#E6EDEF` | hover, inputs |
| `--select` | `#1B3232` | `#DCF0EC` | selected row |
| `--line` | `#2C383E` | `#D0DADE` | borders, tree spine |
| `--fg` / `--fg-dim` / `--fg-faint` | `#DCE4E7` / `#A3B2B9` / `#8C9DA5` | `#132026` / `#44565E` / `#55666E` | text levels |
| `--you` | `#52C7B5` | `#08705F` | your code, links, focus |
| `--fw` | `#93A9CC` | `#3E5C86` | library/framework frames |
| `--heat-1` → `--heat-2` | `#E2A84A` → `#FF7A52` | `#9A5A00` → `#B0391A` | memory magnitude |
| `--crash` | `#FF6B5B` | `#C2321F` | crash path, crash badge |
| `--ai` | `#B9A6FF` | `#5F3FD0` | AI output (always dashed) |

The graphite base has a slight green-teal tint so it is not "VS Code grey" or "GitHub navy". Colour is never the only
signal (NFR-A11Y-04): every coloured element also has an icon, a word or a shape (diamond for the OOM frame, ring for the
culprit frame, dashed border for AI and guesses).

### 4.2 Density

- Row height 24 px for trees and tables (VS Code is 22), 28 px for call-tree rows with chips.
- 13 px UI text, 12.5 px code in trees, 13/20 px in the editor.
- Expert: compact (as above), object ids shown. Plain: 15 px body on the story, rounded numbers with a comparison
  ("about half of all memory"), no object ids, glossary underlines on.
- Radius: 3 px for chips and tags, 6 px for popovers and the peek. Cards are not used for layout; panels and rules are.

### 4.3 Typography

| Role | Face | Size / weight |
|---|---|---|
| UI | Segoe UI Variable Text → Segoe UI → system-ui | 13 / 400, 600 for emphasis |
| Story headline | Segoe UI Variable Display | 26 / 600, tight leading, balanced wrap |
| Section heads | Segoe UI Variable Display | 17 / 600, sentence case |
| Code, frames, classes | Cascadia Mono → Consolas | 12.5–13 |
| Numbers | UI face, `tabular-nums` | right aligned |

No all-caps labels (VS Code's `CALL STACK` style is replaced with sentence-case headings). These faces ship with
Windows 11, so nothing is bundled and there is no licence question. If the founder wants the same look on macOS/Linux,
bundling **Inter** and **JetBrains Mono** (both SIL OFL-1.1) needs a sign-off, because OFL is not on the P3 allow-list.

### 4.4 Icons and motion

- `lucide-react` (ISC) at 16 px, stroke 1.5. Activity kinds have fixed icons: triangle = crashed, cylinder =
  database, moon = sleeping, pause = idle in pool, gear = JVM.
- Motion only answers an action: chevrons rotate 120 ms, folds expand 120 ms, panels resize live. One deliberate
  moment: when a dump finishes indexing, the crash spine draws from your last line down to the OOM frame (300 ms).
  `prefers-reduced-motion` turns all of it off.

---

## 5. The shell

```
┌ title bar: brand · dump / capture time / source ref · [ search Ctrl K ] · Plain|Expert · theme ┐
│act│ side panel        ║ tabs: Incident story │ download-worker-3 ● │ ArchiveDownloader.java   ║ AI     │
│bar│ (per view)        ║ breadcrumbs: dump › Threads › download-worker-3 › readFully          ║ panel  │
│   │                   ║                                                                      ║ (Ctrl I│
│ ▤ │                   ║                      editor area                                     ║ toggles│
│ ⫴ │                   ║                                                                      ║        │
│ ‹›│                   ║                                                                      ║        │
│ ▥ │                   ║                                                                      ║        │
│ ⚑ │                   ║                                                                      ║        │
│ ✦ │                   ║                                                                      ║        │
├───┴───────────────────╨──────────────────────────────────────────────────────────────────────╨────────┤
│ ▲ Crash site certain │ 678 MB in 3.48 M objects │ 9 threads │ ✓ 412 source files │ Ln 88 │ AI: local │ 🔒 Nothing has left this computer │
└───────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Activity bar** (left): Story, Threads, Code, Memory, Findings (greyed with a tooltip until the engine has retained
  sizes), then AI and Settings at the bottom. A red badge counts crashed threads.
- **Side panel** changes with the view: analysis outline, thread list, file explorer. Resizable, collapsible
  (`Ctrl B`), sizes remembered.
- **Editor area**: real tabs, so a thread, a source file and the story can be open together; middle-click closes;
  `Ctrl Tab` cycles; a dot marks the crashed thread's tab. Splitting is a later addition (`Ctrl \`).
- **Breadcrumbs** under the tabs: every segment is a menu (sibling threads, sibling frames, sibling files).
- **AI panel** (right): collapsible, shows the connection and what leaves the machine (§9). When AI is off it shows the
  four connection options from PRD J1 step 4, not an empty chat.
- **Status bar**: facts only. Crash certainty, heap size, thread count, source connection, cursor, AI connection and
  the egress promise. Each item opens its detail.
- **Command palette** (`Ctrl K`, also `Ctrl Shift P`): one box for threads (`@`), classes (`#`), files, symbols and
  commands (`>`). Results grouped, crash path first. See `mock-06-palette-*.png`.
- **Welcome** stays a full-window state with the drop zone, recent analyses and the capture commands; the shell
  appears once a dump is open.

---

## 6. Threads: the code-flow view (the founder's top ask)

Screens: `mock-02-threads-collapsed-*`, `mock-03-threads-expanded-*`, `mock-04-threads-flow-*`.

### 6.1 What the engine can and cannot tell us

- An HPROF dump has, per thread: its name, the `Thread` object, one stack trace, and the objects each frame holds
  (JAVA_FRAME roots). The engine already returns all of that.
- It has **no local variable names** and **no requested allocation size** for the failed allocation.
- It has **no explicit thread state record**, but the `Thread` object's fields do (`threadStatus`, or
  `holder.threadStatus` on JDK 19+), along with `daemon` and `priority`. Reading those is a cheap engine addition (§11).

So the design separates three sources, and labels them: **state** (fact from `threadStatus`), **activity** (a fixed
rule over the top frames, e.g. "parked in `LinkedBlockingQueue.take` inside `ThreadPoolExecutor.getTask` → idle in a
pool"), and **AI summary** (optional, dashed violet, cited).

### 6.2 Collapsed: every thread in one line

Each row answers *what is it doing* before *what is it called*:

```
› ▲ download-worker-3              Was growing a 512 MB in-memory buffer in ArchiveDownloader.readFully…  ▁▁▁▁▁▁███▁▁▁▁■   14 frames, 6 locals
› ⛁ http-nio-8080-exec  2 threads  Waiting for a database response (PostgreSQL) in OrderRepository.find…  ▁▁▁▁█▁▁▁▁▁▁▁▁▁   16 frames, 2 locals
› ☾ scheduling-1                   Sleeping between runs of CacheWarmer.loop                               ▁█▁▁               4 frames, 1 local
› ⏸ download-worker     2 threads  Idle, waiting for work in the download-worker pool                      ▁▁▁▁▁▁▁            7 frames
› ⚙ JVM threads         3 threads  JVM housekeeping threads, no application code                           ▁▁▁                3 frames
```

- **The one-liner** is generated by a deterministic template from activity + first app frame + the largest object a
  local reaches. Templates (Plain wording in brackets):

  | Activity rule | Template |
  |---|---|
  | `OutOfMemoryError.<init>` on stack | Was growing a {size} {kind} in {appFrame} when memory ran out (*…ran out of memory while copying {thing} into one {size} block*) |
  | top frames in a JDBC driver below socket read | Waiting for a database response ({driver}) in {appFrame} |
  | socket read, no driver | Waiting for a network response in {appFrame} |
  | `Unsafe.park` under `*BlockingQueue.take/poll` under `ThreadPoolExecutor.getTask` | Idle, waiting for work in the {pool} pool |
  | `Object.wait` / `LockSupport.park` elsewhere | Waiting on a lock in {appFrame} |
  | monitor-enter state | Blocked, waiting for a lock held by another thread |
  | `Thread.sleep` | Sleeping in {appFrame} |
  | runnable, app frame on top | Running {appFrame} |
  | no app frame, JVM thread names | JVM housekeeping threads, no application code |
  | none match | Running {topFrame} |

- **Stack strip**: one cell per frame, entry point on the left, teal for your code, slate for libraries, grey for JDK,
  red for the OOM frame. It shows at a glance *where in the stack your code sits*, and makes identical stacks obvious.
- **Grouping**: by activity (default), by pool (thread name minus trailing digits/ids), or none. Threads with the same
  stack hash collapse into one row "2 threads, same stack"; expanding lists their names.
- **Filters** (side panel chips): runs your code, has locals, crashed/blocked, show JVM threads; free-text filter over
  names, classes and methods. A filter never hides silently: the header says "4 of 9 shown".
- The crashed thread is always first and expanded on open.

### 6.3 Expanded: a call tree you read top to bottom

```
  Read top to bottom: how the thread got to the line where memory ran out.   (activity inferred by a fixed rule, not AI)
  ●  ⌄ 6 JDK frames: Thread pool plumbing
  ●  com.example.shop.files.ExportJob.run                                 [3 locals]        ExportJob.java:42
  ●  com.example.shop.files.ArchiveDownloader.download                    [1 local]         ArchiveDownloader.java:61
  ◉  com.example.shop.files.ArchiveDownloader.readFully  Last line of your code [2 locals 512 MB] ArchiveDownloader.java:88
  ┃    ┌ Object                 Id        Holds                              Own size
  ┃    │ ByteArrayOutputStream  0x7f01b8  byte[536,870,912] via buf 512 MB   24 B    Inspect · Show in code
  ┃    │   Probably the variable "buffer", matched by type in the source
  ┃    └ A heap dump stores which objects a frame holds, not the variable names…
  ┃  ⌄ 4 JDK frames: JDK stream copy
  ┃      java.io.InputStream.transferTo                                                     InputStream.java:796
  ┃      …
  ◆  Memory ran out here (OutOfMemoryError)                                                OutOfMemoryError.java:48
```

- **Order.** Default *Entry point first* (how the code flowed, top to bottom), because that is how people read code.
  *Newest call first* (jstack/debugger order) is one toggle away and remembered per user. Expert defaults may differ.
- **Folding.** Consecutive non-app frames fold into one ribbon labelled with *what* they are, from a rule table
  (thread pool plumbing, Spring MVC request handling, PostgreSQL driver, socket read, JDK stream copy, reflection…).
  The OOM frame never folds. Library frames get their own colour; "your code" is the configured app packages (from the
  source index, overridable in Settings), not "everything outside `java.`".
- **The crash path** is a red spine from the last line of your code down to the OOM diamond. The culprit frame has a
  ring and the words "Last line of your code".
- **Locals** open inline as a small table: type, id (Expert), what it holds (the biggest object reachable through one
  field, until retained sizes exist), own size, and actions *Inspect* and *Show in code*. Variable names are a guess
  from the source by type, dashed and labelled as such. Values (strings, primitives) show as plain text, masked when
  classified as personal data.
- **Keyboard.** It is an ARIA tree: `↑/↓` move, `→` expands a fold or opens locals, `←` collapses or goes to parent,
  `Enter` opens the line in the code view, `Space` toggles locals, `Home/End`, type-ahead. One tab stop per tree.

### 6.4 Flow map: all threads as one picture

`mock-04-threads-flow-*.png`. All threads merged into a prefix tree (like a flame graph turned sideways): entry point on
the left, shared callers shared, edge labels say how many threads take that path. Only app frames and folds are nodes,
so a 16-frame stack becomes 4–6 nodes. The crash path is red; nodes of your code are teal and click through to the line.
Layout by **dagre** (MIT), rendering by **@xyflow/react** (MIT). Keyboard: arrows walk the graph, `Enter` opens code;
a table of the same paths is one click away (NFR-A11Y-03). The same component later draws retention paths (SCR-09).

### 6.5 Plain mode on the same view

Plain hides object ids, shows "Your code" and "Java/library code" instead of package names on folds, rounds sizes,
and keeps the one-liners, which are the main content. Nothing moves.

---

## 7. Code view (SCR-08)

Screen: `mock-05-code-*.png`.

- **Explorer** filtered by default to "files on a stack or holding memory", each with a heat or thread badge. "Libraries
  without source" is listed honestly with the next action (add source jars; decompile later).
- **Monaco theme** generated from the same tokens (`theme/monacoTheme.ts`), switched live with the app theme.
- **Gutter annotations** (glyph margin, icon + colour + aria label): `!` crash line, teal square = on a stack, heat
  square = allocates/holds memory. Hover shows plain text (Markdown escaped, §12).
- **Code lens above the crash line**: "Memory ran out inside this call on download-worker-3. The buffer had reached
  512 MB." with actions *Show thread*, *Peek buffer*, *Ask AI*.
- **Inline values** after the line (Monaco `after` decorations): `buffer.count = 536,870,912`; guesses are dashed
  ("buffer holds 512 MB (matched by type)").
- **Peek** (a Monaco view zone under the line): tabs *Fields*, *Kept alive by* (retention path, next engine release),
  *Similar objects*; field tree with sizes; first bytes with a content sniff ("looks like a ZIP file").
- **Call stack pane** (right, resizable): the selected thread's stack in debugger order with the same folds; selecting a
  frame moves the editor; moving the cursor onto an annotated line selects the frame. A *Locals* section and "Other
  threads in this file" follow. Selection lives in one store (§9), so stack, editor, threads view and breadcrumbs never
  disagree (fixes A5).
- **No source** is a real state: the frame list still works, the editor shows "No source for `X` in the connected
  folder" with *Connect a folder*, *Add source jar*, and (GA) *Decompile*. Decompiled code gets a banner.

---

## 8. Incident story (SCR-05)

Screens: `mock-01-story-*.png`, `mock-07-story-plain-light.png`.

1. **Verdict tags**: Crash site (fact), Severity (rule), AI assessment (dashed violet, only when AI ran).
2. **Headline** from a template; Plain and Expert wordings differ, facts do not.
3. **Lede**: the single most important number with a comparison ("76% of all memory").
4. **What happened**: numbered steps along the crash path (it *is* a sequence), each with a citation chip that opens
   the line or the frame.
5. **Memory at a glance**: top holders with heat bars and a one-line note; "shallow sizes" is stated, retained sizes
   are promised, not faked.
6. **Suggested next steps**: each labelled *Suggestion from the dump* (deterministic, FR-NC-04) or *AI suggestion*,
   with its evidence.
7. **Threads when the dump was written**: activity groups with counts, each a link into the Threads view.
8. **No crash site** variant: headline becomes "No thread was running out of memory when this dump was taken", the
   memory section moves up, next steps suggest capturing with `-XX:+HeapDumpOnOutOfMemoryError`.

---

## 9. Architecture

### 9.1 Component tree

```
apps/desktop/src/
  main.tsx                    # providers; dev mock gate (exists)
  app/
    App.tsx                   # shell layout only
    router.ts                 # hash routes <-> Location (deep links, FR-VIEW-13)
    commands.ts               # command registry: id, title, keys, run(); palette + shortcuts read it
    keymap.ts                 # tinykeys bindings from commands.ts
  ipc/
    api.ts                    # the ONLY file that calls invoke(); typed wrappers
    types.ts                  # payload types (mirror §11)
    queries.ts                # TanStack Query hooks: useReport, useThreads, useThreadStack(serial)…
  state/
    workspace.ts              # zustand: tabs, active tab, panel sizes, side/AI panel open
    selection.ts              # zustand: { threadSerial, frameIndex, objectId, file, line } + back/forward stack
    prefs.ts                  # zustand persist: theme, mode, stackOrder, appPackages
  theme/
    tokens.css                # §4.1 tokens, dark + light
    monacoTheme.ts            # tokens -> monaco.editor.defineTheme
  shell/                      # TitleBar, ActivityBar, SidePanel, EditorTabs, Breadcrumbs, StatusBar,
                              # CommandPalette (cmdk), AiPanel, Welcome, Progress
  features/
    story/                    # StoryView, WhatHappened, MemoryGlance, NextSteps, ThreadsGlance
    threads/
      model/frames.ts         # origin(frame, appPackages), foldRules, buildRows(thread, order, openFolds)
      model/activity.ts       # activity rules + one-liner templates (moves to Rust later, same output shape)
      ThreadsView.tsx ThreadList.tsx ThreadRow.tsx StackStrip.tsx CallTree.tsx LocalsTable.tsx
      flow/FlowMap.tsx flow/layout.ts   # prefix tree + dagre
    code/                     # CodeView, Explorer, CallStackPane, decorations.ts, PeekZone.tsx
    memory/                   # HistogramView (virtual, server-paged)
    inspector/                # ObjectInspector drawer with back stack (FR-VIEW-10)
  ui/                         # Button, Tag (fact|rule|ai), Cite, Chip, Segmented, TreeRow, VirtualList,
                              # EmptyState, ErrorState, Kbd, Tooltip (Radix)
  dev/mockIpc.ts              # dev-only fake engine (exists)
```

Rules: features never call `invoke`; they use `ipc/queries.ts`. `model/` files are pure and unit-tested. Every heap
string reaches the DOM as a React text child.

### 9.2 State management

- **Engine data = server state.** TanStack Query, keyed by `[dumpId, …]`, `staleTime: Infinity` (a dump never
  changes), cleared on `open_dump`. Large lists are paged (`useInfiniteQuery`) so the UI never holds a million rows.
- **UI state = zustand**, three small stores (workspace, selection, prefs). `prefs` persists to `localStorage` now and
  to `tauri-plugin-store` when Settings (FR-SET) lands.
- **One selection.** Threads view, call stack pane, editor and breadcrumbs read and write `selection`. Navigation pushes
  to a back/forward stack (`Alt ←/→`), which also gives the inspector its back stack.
- **Deep links.** `router.ts` maps `#/threads/31/frame/5`, `#/code/<path>:88`, `#/object/0x7f01b8` to `selection` and
  back, so every view state can be copied (FR-VIEW-13).

### 9.3 Libraries (verified on the npm registry, 2026-10-27)

| Package | Version | Licence | Why |
|---|---|---|---|
| react-resizable-panels | 4.15.0 | MIT | resizable shell panels (`Group`/`Panel`/`Separator`, keyboard-resizable) |
| cmdk | 1.1.1 | MIT | command palette (deps: Radix dialog/id/primitive, MIT) |
| @tanstack/react-virtual | 3.14.23 | MIT | virtual trees and lists |
| @tanstack/react-table | 8.21.3 | MIT | headless tables (histogram, locals, values) |
| @tanstack/react-query | 5.105.0 | MIT | IPC data cache |
| zustand | 5.0.16 | MIT | UI state |
| @xyflow/react | 12.12.0 | MIT | flow map, later retention graph |
| @dagrejs/dagre | 3.1.3 | MIT | graph layout (elkjs 0.12.0 is EPL-2.0 OR GPL-3.0: rejected) |
| lucide-react | 1.62.0 | ISC | icons |
| @radix-ui/react-tooltip / -context-menu / -dropdown-menu / -dialog / -tabs / -toggle-group / -popover / -collapsible | 1.4.1 / 2.4.1 / 2.2.1 / 1.3.1 / 1.2.1 / 1.2.1 / 1.3.1 / 1.2.1 | MIT | accessible primitives |
| tinykeys | 4.0.1 | MIT | shortcuts |
| clsx | 2.1.1 | MIT | class names |
| react-markdown | 10.1.0 | MIT | AI answers (raw HTML off, links/images stripped) |
| echarts / echarts-for-react | 6.1.0 / 3.0.6 | Apache-2.0 (NOTICE) / MIT | treemap, sunburst (GA) |
| i18next / react-i18next | 26.5.11 / 17.1.9 | MIT | copy strings, Plain/Expert wording |
| @tauri-apps/plugin-store | 2.5.0 | MIT OR Apache-2.0 | persisted prefs (with FR-SET) |
| *dev only:* vitest | 5.0.5 | MIT | unit tests |
| *dev only:* @testing-library/react | 16.3.3 | MIT | component tests |
| *dev only:* @playwright/test | 1.64.1 | Apache-2.0 | e2e against the dev mock |
| *dev only:* @axe-core/playwright (axe-core) | 4.14.0 | MPL-2.0 | WCAG checks; unmodified, not shipped |

All are bundled by Vite; nothing loads at runtime from a CDN. Add a `pnpm licenses list` check to CI next to
`cargo deny` (Task 0.1).

---

## 10. Accessibility (WCAG 2.2 AA) and keyboard

- Contrast: tokens in §4.1 pass 4.5:1 for text on every surface; focus ring is 2 px `--focus`, never removed (2.4.7,
  2.4.11 focus not obscured: sticky headers leave room).
- Not colour alone: icons and words with every colour (1.4.1). Heat bars carry the number in text.
- Structure: landmarks (`banner`, `navigation`, `main`, `complementary`, `contentinfo`), one `h1` per view, skip link
  to the editor area (2.4.1).
- Trees use the ARIA tree pattern with roving tabindex; tables are real tables; the flow map has a table twin and
  arrow-key traversal (NFR-A11Y-02/03).
- Gutter annotations have `aria-label`s and are also listed in the call stack pane (NFR-A11Y-05).
- Target size ≥ 24×24 px for all pointer targets (2.5.8). Dragging the splitters has a keyboard alternative (2.5.7):
  focus a separator and use arrows.
- 200% text zoom reflows panels into tabs below 1100 px; reduced motion honoured (NFR-A11Y-06).
- `axe` runs in Playwright on every view in both themes (Task 6.2).

**Keyboard map**

| Keys | Action |
|---|---|
| `Ctrl K` / `Ctrl Shift P` | Command palette (`@` threads, `#` classes, `>` commands) |
| `Ctrl 1…5` | Story, Threads, Code, Memory, Findings |
| `Ctrl Shift C` | Go to crash site (thread + line) |
| `Ctrl B` / `Ctrl I` | Toggle side panel / AI panel |
| `Ctrl Tab`, `Ctrl W` | Next tab, close tab |
| `Alt ←` / `Alt →` | Back / forward through selections |
| `F6` | Move focus between title bar, side panel, editor, AI panel, status bar |
| In a tree: `↑ ↓ ← → Home End`, `Enter`, `Space`, type-ahead | Move, expand/collapse, open in code, toggle locals |
| In code: `F12` / `Shift F12` / `Alt F12` | Definition / references (best effort) / peek |
| `F8` / `Shift F8` | Next / previous heap annotation in the file |
| `Ctrl Shift M` | Toggle Plain / Expert |

---

## 11. New IPC commands for the engine team

All are Tauri commands returning `Result<T, String>`; all heavy work on `spawn_blocking`; all lists bounded. Types in
TypeScript as they will appear in `ipc/types.ts`; the Rust structs mirror them with `serde(rename_all = "snake_case")`.

**Needed for Phases 1–3 (can be derived from what `heap-core` already parses):**

```ts
// 1. One row per thread, no frames (today `threads` returns every frame of every thread).
thread_overview(): ThreadOverview[]
interface ThreadOverview {
  serial: number; name: string; object_id: number;
  state: "runnable" | "blocked" | "waiting" | "timed_waiting" | "sleeping" | "parked" | "new" | "terminated" | null; // from Thread.threadStatus; null if absent
  daemon: boolean | null;
  pool_key: string;                 // name with trailing digits/ids removed: "download-worker"
  stack_hash: string;               // identical-stack grouping
  activity: { kind: ActivityKind; rule_id: string; frame_index: number | null };
  summary: string;                  // deterministic one-liner (Expert wording); plain_summary for Plain
  plain_summary: string;
  frame_count: number; app_frame_count: number; locals_count: number;
  first_app_frame: number | null;   // the "last line of your code"
  is_crash: boolean;
  strip: ("app" | "lib" | "jdk" | "oom")[];
}
type ActivityKind = "crashed" | "allocating" | "waiting_db" | "waiting_network" | "idle_pool" | "waiting_lock"
                  | "blocked" | "sleeping" | "running" | "jvm" | "unknown";

// 2. One thread's frames, origins and folds, fetched on expand.
thread_stack(serial: number): { frames: FrameView[]; folds: Fold[] }
interface FrameView extends Frame {          // Frame = today's {class_name, method, source_file, line, native, locals}
  origin: "app" | "lib" | "jdk"; locals_detail: LocalRef[];
}
interface Fold { start: number; end: number; label: string }   // inclusive frame indices, top-first
interface LocalRef {
  object_id: number; class_name: string; shallow_bytes: number;
  largest_reachable: { via_field: string; class_name: string; bytes: number; length: number | null } | null;
  preview: ValuePreview | null;              // strings/boxed primitives
}
interface ValuePreview { text: string; truncated: boolean; masked: boolean; untrusted: true }

// 3. Object inspector and peek.
object_summary(ids: number[]): ObjectSummary[]          // max 500 ids
interface ObjectSummary {
  id: number; class_name: string; kind: "instance" | "object_array" | "primitive_array" | "class";
  shallow_bytes: number; length: number | null; preview: ValuePreview | null;
  first_bytes_hex: string | null;            // primitive byte[] only, max 16 bytes
}
object_fields(id: number, offset: number, limit: number): { fields: FieldView[]; total: number }
interface FieldView { name: string; type: string; value: { kind: "null" | "ref" | "primitive"; display: string; ref: number | null } }

// 4. Paged, sorted histogram for 1M+ rows.
histogram_page(q: { filter?: string; sort: { by: "shallow" | "objects" | "name"; desc: boolean };
                    rollup: "class" | "package"; offset: number; limit: number /* ≤ 1000 */ }):
  { rows: HistogramRow[]; total_rows: number; total_bytes: number }

// 5. Palette search across the analysis.
search(q: { text: string; scopes: ("thread" | "frame" | "class" | "file" | "symbol")[]; limit: number /* ≤ 200 */ }):
  SearchHit[]
interface SearchHit { kind: string; label: string; detail: string; target: NavTarget; score: number }
type NavTarget = { thread: number; frame?: number } | { file: string; line?: number } | { class_name: string } | { object: number };

// 6. Code view data.
list_source_files(q: { hot_only: boolean }): SourceTreeNode[]
interface SourceTreeNode { path: string; dir: boolean; bytes_held: number | null; thread_count: number }
source_annotations(path: string): LineAnnotation[]
interface LineAnnotation {
  line: number; kind: "crash" | "frame" | "local" | "allocation" | "field";
  threads: number[]; bytes: number | null; label: string;
  confidence: "exact" | "by_type" | "heuristic"; object_id: number | null; variable: string | null;
}

// 7. Progress (PRD J3) as a Tauri Channel passed to open_dump.
open_dump(path: string, on_progress: Channel<Progress>): Report
interface Progress { stage: "reading" | "indexing" | "threads" | "sizes" | "done"; done: number; total: number;
                     early_signal?: { kind: "crash_site" | "biggest_class"; text: string } }
cancel_analysis(): void
// Status: the Rust progress Channel and cancel_analysis are not yet implemented; scheduled before release.
```

**Needed once the next engine release lands (reserved in the UI now):**

```ts
// refined by sub-project A (implemented; see apps/desktop/src/ipc/types.ts)
dominators(parent: number | null, offset: number, limit: number): DominatorPage
retained_sizes(ids: number[] /* ≤ 500 */): RetainedSize[]      // retained_bytes null = unknown id
retention_paths(object_id: number, max_paths: number): RetentionPaths

interface DominatorRow { id: number; class_name: string; kind: ObjectSummary["kind"]; shallow_bytes: number; retained_bytes: number; child_count: number }
interface DominatorPage { rows: DominatorRow[]; total: number }
interface RetainedSize { id: number; retained_bytes: number | null }
interface PathHop { object: number; class_name: string; field: string | null; root_kind: string | null }
interface RetentionPaths { paths: PathHop[][]; weak_only: boolean; truncated: boolean }
findings(): Finding[]                       // doc 03 §3.5 shape
ai_status(): AiConnection | null            // J12
ai_ask(req: { question: string; context: NavTarget[] }, on_event: Channel<AiEvent>): void   // claims[] + citations, §9.3
```

Placement: the activity classifier, fold rules and one-liner templates belong in `heap-core` (a `threads` module) so
the CLI and MCP server print the same sentences. Until then the UI implements them in `features/threads/model/`
behind exactly these shapes, so swapping to Rust is a change in `queries.ts` only.

---

## 12. Performance and safety budgets

**10k+ frames.** Overview never ships frames; stacks load per thread on expand (`thread_stack`). Trees render a
flattened visible-rows array through `@tanstack/react-virtual` (24/28 px rows, overscan 10), so 2,000 threads × 50
frames costs the same as 20. Fold and row building is O(frames) and memoised per `(serial, order, openFolds)`.
Identical stacks are grouped by `stack_hash` before rendering. The flow map shows app frames and folds only, and
collapses beyond 300 nodes into "N more paths" (dagre lays out 300 nodes in well under 100 ms).

**1M-row tables.** Sorting, filtering and roll-up run in Rust; the UI asks for 200-row pages around the viewport,
keeps at most ~10 pages cached, and shows `total_rows` for the scrollbar. Filter input is debounced 150 ms and old
requests are dropped by query key.

**Startup.** Monaco, xyflow and ECharts are lazy chunks; the story renders from `Report` alone. Target: first paint of
the story < 300 ms after `open_dump` returns; interactions < 200 ms p95 (doc 03 §7).

**Untrusted heap content.**
- React text children only; no `dangerouslySetInnerHTML` anywhere (lint rule).
- Monaco hovers and code lenses: `isTrusted: false`, `supportHtml: false`, and every heap-derived string passes
  `escapeMarkdown()` (fixes A11).
- Values carry `untrusted: true` from IPC; long strings are truncated and control/bidi characters are shown as
  escapes (e.g. `‮`), so a value cannot reorder surrounding text.
- AI answers via `react-markdown` with `skipHtml`, links and images disallowed; every AI block is labelled and dashed.
- The CSP in `tauri.conf.json` stays as is; the redesign needs no new source.

---

## 13. Mapping to PRD screens

| PRD screen | In the new shell | Phase |
|---|---|---|
| SCR-01 Welcome & onboarding | Full-window welcome; role picker sets Plain/Expert; AI connection step | 3 (onboarding parts with FR-SET) |
| SCR-02 Home | Welcome with recent analyses + drop zone | 3 |
| SCR-03 New analysis | Dialog over welcome: dump card, sources, version | later (needs ingestion work) |
| SCR-04 Progress | Status bar + editor-area progress with stages and early signals (Channel) | 3 |
| SCR-05 Overview / story | First editor tab, §8 | 3 |
| SCR-06 Findings list | Activity "Findings" view; side list + table | after engine findings |
| SCR-07 Finding detail | Editor tab with Story · Evidence · Code · Retention · Values · Fix sub-tabs | after engine findings |
| SCR-08 Code (IDE) | Code view, §7 | 2 |
| SCR-09 Retention graph | Flow-map component in "Kept alive by" peek and its own tab | after retention paths |
| SCR-10 Dominators | Memory view, tree mode (virtual) | after dominators |
| SCR-11 Threads & locals | Threads view, §6 | 1 |
| SCR-12 Values / inspector | Inspector drawer + virtual values table | 5 |
| SCR-13 Histogram | Memory view, table mode (paged) | 5 |
| SCR-14 Compare / timeline | Split editor, two dumps | GA |
| SCR-15 AI panel | Right panel, §5 | 6 (shell), AI features later |
| SCR-16 Egress preview | Modal from the AI panel | with AI |
| SCR-17 Export | Command + dialog | later |
| SCR-18 Settings | Editor tab "Settings", sections per FR-SET | later |
| SCR-19 Audit log | Settings section + status-bar lock opens it | later |
| SCR-20 Connect AI tools (MCP) | Settings section | later |
| SCR-21 Query | Editor tab with Monaco | GA |
| SCR-22 Fix / diff | Monaco diff editor tab | GA |
| SCR-23 AI connections | Settings section | later |

---

## 14. Open questions for the founder

1. Approve direction C ("Provenance workbench") and the palette in §4.1?
2. Default stack order: *entry point first* for everyone, or *newest first* in Expert mode?
3. OK to rely on Windows system fonts now, and decide on bundling Inter/JetBrains Mono (SIL OFL) for macOS/Linux later?
4. Should the activity rules and one-liners move into `heap-core` (shared with CLI/MCP) as proposed in §11?

---

## 15. Implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the current single-page UI with the Provenance workbench: IDE shell, threads code-flow view, synced
code view and incident story, on today's IPC plus the commands in §11.

**Architecture:** React 19 shell built from `react-resizable-panels`; engine data through TanStack Query hooks in
`ipc/queries.ts`; UI state in three zustand stores; pure, unit-tested models for frames, activity and layout. Each phase
ships behind the current UI until it reaches parity, then replaces it.

**Tech Stack:** React 19, TypeScript, Vite 8, Tailwind 4 (tokens as CSS variables), Monaco, cmdk, Radix, TanStack
Query/Virtual/Table, zustand, @xyflow/react + @dagrejs/dagre, vitest, Playwright, axe.

**Spec:** this document, §1–§14, and the mockup in `docs/ui/mockup/`.

### Global Constraints

- Licences: MIT, Apache-2.0, BSD, ISC (MPL-2.0 unmodified, dev only). Versions as pinned in §9.3. No runtime CDN.
- Only `src/ipc/api.ts` imports `@tauri-apps/api/core` `invoke`.
- Heap-derived text is rendered as React text; no `dangerouslySetInnerHTML`; Markdown sinks use `escapeMarkdown()`.
- Contrast ≥ 4.5:1 for text; tokens exactly as §4.1.
- Do not edit `crates/` or `testing/`; do not run `cargo build` for the desktop crate. Verify UI with `pnpm build`
  and `pnpm test` in `apps/desktop`.
- No company names from private sources; never commit `*.hprof`.
- Copy: sentence case, no all-caps labels, "Last line of your code", "Memory ran out here", "matched by type".

### Review Focus

1. **Thread with zero frames** (e.g. "Signal Dispatcher"): row shows "No stack recorded", strip empty, no crash
   spine, no exception. Test in Task 1.1 and 1.3.
2. **Stack with no app frames, or all app frames** (pure JDK thread; app packages not configured): no culprit ring,
   folds still sensible, never "Last line of your code" on a JDK frame. Test in Task 1.1.
3. **Hostile thread or string names** (`<img src=x>`, `**[x](y)**`, RTL override `‮`): shown literally in tree,
   tabs, palette and Monaco hover. Test in Task 1.3 and 2.2.
4. **Huge dumps**: 2,000 threads × 200 frames render with < 100 DOM rows and stay responsive. Test in Task 1.3.
5. **No source connected / class not found / line beyond end of file**: code view shows the right empty state and the
   call stack still works; no Monaco error. Test in Task 2.2.

---

#### Phase 0: Foundations

### Task 0.1: Test harness and licence check

**Files:** Modify `apps/desktop/package.json`; Create `apps/desktop/vitest.config.ts`, `apps/desktop/playwright.config.ts`, `apps/desktop/e2e/smoke.spec.ts`, `apps/desktop/scripts/check-licenses.mjs`.

**Interfaces:** Produces scripts `pnpm test` (vitest run), `pnpm e2e` (Playwright against `pnpm dev`, using `src/dev/mockIpc.ts`), `pnpm licenses:check`.

- [ ] Add dev deps `vitest@5.0.5 @testing-library/react@16.3.3 @playwright/test@1.64.1 @axe-core/playwright@4.14.0 jsdom`.
- [ ] Write `e2e/smoke.spec.ts`: `test("opens the mock dump", …)` navigates to `/`, expects text `Memory ran out on thread`.
- [ ] Write `check-licenses.mjs`: runs `pnpm licenses list --json --prod`, fails on any licence not in `MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, 0BSD, MIT OR Apache-2.0, Apache-2.0 OR MIT`.
- [ ] Run `pnpm e2e` → 1 passed; `pnpm licenses:check` → exit 0.
- [ ] Commit `chore(desktop): vitest, playwright and licence check`.

### Task 0.2: IPC boundary and query hooks

**Files:** Create `src/ipc/types.ts`, `src/ipc/queries.ts`, `src/ipc/escape.ts`, `src/ipc/escape.test.ts`; Modify `src/api.ts` → move to `src/ipc/api.ts` (add `startupRequest()`), update imports in `App.tsx`.

**Interfaces:** Produces `api.startupRequest(): Promise<{dump: string|null; sources: string|null}>`; hooks `useReport()`, `useThreads()`, `useSource(className)`; `escapeMarkdown(s: string): string`; `visibleText(s: string, max = 500): { text: string; truncated: boolean }` (control and bidi chars → `\uXXXX`).

- [ ] Test `escapeMarkdown("**[x](y)**")` returns `"\\*\\*\\[x\\]\\(y\\)\\*\\*"`; `visibleText("a‮b").text === "a\\u202Eb"`; `visibleText("x".repeat(600)).truncated === true`.
- [ ] Run `pnpm test` → FAIL (module missing). Implement. Run → PASS.
- [ ] Grep check: `rg "from \"@tauri-apps/api/core\"" src` matches only `src/ipc/api.ts` (and `src/dev/mockIpc.ts` imports only `mocks`).
- [ ] Use `escapeMarkdown` in the current `CodeView` glyph hover (fixes A11 now).
- [ ] `pnpm build` passes. Commit `refactor(desktop): single IPC boundary, query hooks, markdown escaping`.

### Task 0.3: Tokens, themes and Monaco theme

**Files:** Create `src/theme/tokens.css`, `src/theme/monacoTheme.ts`, `src/theme/contrast.test.ts`; Create `src/state/prefs.ts`; Modify `src/styles.css` (import tokens, drop old palette).

**Interfaces:** Produces `usePrefs(): { theme: "dark"|"light"|"system"; mode: "plain"|"expert"; stackOrder: "entry"|"newest"; appPackages: string[]; set… }`; `applyMonacoTheme(theme: "dark"|"light"): void` defining `heapai-dark` / `heapai-light`.

- [ ] Test `contrast.test.ts`: parses `tokens.css`, asserts every text token × surface pair in §4.1 is ≥ 4.5.
- [ ] Implement tokens exactly as §4.1; `data-theme` on `<html>` follows `prefs.theme` and `matchMedia` live.
- [ ] Run `pnpm test` → PASS. Commit `feat(desktop): design tokens and live Monaco theme`.

### Task 0.4: Shell layout

**Files:** Create `src/shell/{TitleBar,ActivityBar,SidePanel,EditorTabs,Breadcrumbs,StatusBar}.tsx`, `src/state/workspace.ts`, `src/state/selection.ts`, `src/app/router.ts`, `src/app/router.test.ts`; Modify `src/App.tsx` (shell only; current views mounted as tabs).

**Interfaces:** Produces `useWorkspace(): { tabs: Tab[]; active: string; open(tab: Tab): void; close(id: string): void; sizes: Record<string, number[]> }` with `Tab = { id: string; kind: "story"|"threads"|"thread"|"file"|"memory"; title: string; ref?: NavTarget }`; `useSelection(): { thread?: number; frame?: number; object?: number; file?: string; line?: number; select(t: NavTarget): void; back(): void; forward(): void }`; `parseHash(h: string): NavTarget | null`, `toHash(t: NavTarget): string`.

- [ ] Test router round-trip: `toHash({thread: 31, frame: 5}) === "#/threads/31/frame/5"` and `parseHash` returns it; unknown hash → `null`.
- [ ] Implement shell with `react-resizable-panels@4.15.0` (`Group`, `Panel`, `Separator`); sizes persisted via `workspace`.
- [ ] E2E `shell.spec.ts`: separator focusable and `ArrowLeft` shrinks the side panel; status bar shows "Nothing has left this computer".
- [ ] `pnpm test && pnpm e2e` → PASS. Commit `feat(desktop): IDE shell with resizable panels, tabs, status bar`.

### Task 0.5: Command registry, shortcuts and palette

**Files:** Create `src/app/commands.ts`, `src/app/keymap.ts`, `src/shell/CommandPalette.tsx`, `e2e/palette.spec.ts`.

**Interfaces:** Produces `registerCommand(c: { id: string; title: string; keys?: string; run(): void; when?(): boolean }): void`, `commands(): Command[]`. Palette prefixes `>` commands, `@` threads, `#` classes; until `search` IPC exists, it searches `useThreads()` and `useReport().top_classes` client-side.

- [ ] E2E: `Control+K` opens a dialog named "Command palette"; typing `@download` lists `download-worker-3`; `Enter` opens its thread tab; `Escape` closes and focus returns to the opener.
- [ ] Register §10 keymap commands that exist so far (`Ctrl 1-4`, `Ctrl B`, `Ctrl Shift C`, `Ctrl Shift M`).
- [ ] `pnpm e2e` → PASS. Commit `feat(desktop): command palette and shortcuts`.

#### Phase 1: Threads code-flow (on today's `threads` IPC)

### Task 1.1: Frame model (origin, folds, rows)

**Files:** Create `src/features/threads/model/frames.ts`, `frames.test.ts`.

**Interfaces:** Produces `origin(f: Frame, appPackages: string[]): "app"|"lib"|"jdk"`; `FOLD_RULES: [RegExp, string][]` (labels exactly as §6.3: "Thread pool plumbing", "JDK stream copy", "Socket read", "PostgreSQL driver", "Spring MVC request handling", "Thread parking", fallback "Library code"); `buildRows(t: ThreadInfo, opts: { order: "entry"|"newest"; appPackages: string[]; openFolds: Set<string> }): Row[]` where `Row = { kind: "frame"; index: number; frame: Frame; origin; culprit: boolean; oom: boolean; depth: 0|1 } | { kind: "fold"; key: string; label: string; count: number; allJdk: boolean; open: boolean }`; `appPackagesFrom(classNames: string[]): string[]` (common prefixes of classes found in the source index; fallback: non-JDK, non-`org.`/`com.sun.` top 2 segments).

- [ ] Tests, using the mock's `download-worker-3` stack: entry order gives `[fold(6,"Thread pool plumbing"), ExportJob.run, download, readFully(culprit), fold(4,"JDK stream copy"), OOM]`; newest order is the reverse with the same folds; `org.postgresql.*` → `"lib"`; zero frames → `[]`; all-JDK stack → one fold, no culprit; OOM frame never inside a fold; open fold emits its frames with `depth: 1`.
- [ ] Run → FAIL; implement; run → PASS. Commit `feat(threads): frame origin, folding and row model`.

### Task 1.2: Activity rules and one-liners

**Files:** Create `src/features/threads/model/activity.ts`, `activity.test.ts`.

**Interfaces:** Consumes `origin` from Task 1.1. Produces `classify(t: ThreadInfo, appPackages: string[]): { kind: ActivityKind; rule_id: string; frame_index: number|null }` and `summarize(t, activity, mode: "plain"|"expert"): string`, `poolKey(name: string): string`, `stackHash(t): string`, matching §11 `ThreadOverview` fields.

- [ ] Tests: crash stack → `crashed`, summary starts "Was growing" only when the culprit holds a large local, else "Ran out of memory in {method}"; postgres socket stack → `waiting_db` "Waiting for a database response (PostgreSQL) in OrderRepository.findByCustomer"; pool park → `idle_pool` "Idle, waiting for work in the download-worker pool"; `Thread.sleep` → `sleeping`; "Reference Handler"/"Finalizer"/"Signal Dispatcher" → `jvm`; unknown → `unknown` with "(no rule matched)"; `poolKey("http-nio-8080-exec-7") === "http-nio-8080-exec"`; equal frames → equal `stackHash`.
- [ ] Run → FAIL; implement; run → PASS. Commit `feat(threads): deterministic activity rules and summaries`.

### Task 1.3: Threads view (list, rows, call tree, locals)

**Files:** Create `src/features/threads/{ThreadsView,ThreadList,ThreadRow,StackStrip,CallTree,LocalsTable}.tsx`, `CallTree.test.tsx`, `e2e/threads.spec.ts`; Modify `src/dev/mockIpc.ts` (add a `?mock=big` switch: 2,000 threads × 200 frames, and one thread named `<img src=x onerror=alert(1)>‮`).

**Interfaces:** Consumes Tasks 1.1–1.2, `useThreads()`, `useSelection()`. `CallTree` props `{ thread: ThreadInfo; order; onOpenFrame(index: number): void }`, rendered through `@tanstack/react-virtual`, ARIA `tree`/`treeitem`, roving tabindex.

- [ ] Component test: arrow keys move focus row by row; `ArrowRight` on a fold opens it; `Enter` calls `onOpenFrame(5)` on readFully; one element with `tabindex=0` per tree.
- [ ] E2E: crashed thread first and expanded; "2 threads, same stack" on `http-nio-8080-exec`; filter "postgres" leaves one group and header says "1 of 5 groups shown"; `?mock=big` renders < 100 `[role=treeitem]` nodes and scrolls; the hostile name appears literally and no dialog fires.
- [ ] Locals table shows type, own size and "Probably the variable…" only when a guess exists (none yet: column hidden until `source_annotations`).
- [ ] `pnpm test && pnpm e2e` → PASS. Commit `feat(threads): code-flow view with folds, crash spine and locals`.

#### Phase 2: Code view

### Task 2.1: Call stack pane synced with selection

**Files:** Create `src/features/code/CallStackPane.tsx`, `e2e/code-sync.spec.ts`; Modify `CodeView` into `src/features/code/CodeView.tsx`.

**Interfaces:** Consumes `buildRows` (order `"newest"`), `useSelection()`. Selecting a frame calls `select({thread, frame})`; the editor reacts to `selection.file/line`.

- [ ] E2E: open `http-nio-8080-exec-4` from Threads, press `Enter` on `OrderRepository.findByCustomer`; call stack pane shows that thread (not the crash thread) with the frame selected; `Alt+ArrowLeft` returns to the previous selection.
- [ ] Method names never truncate before the class: class column ellipsises first (CSS test via E2E bounding boxes).
- [ ] Commit `feat(code): call stack pane synced with editor and threads`.

### Task 2.2: Monaco decorations, code lens and empty states

**Files:** Create `src/features/code/decorations.ts`, `decorations.test.ts`, `src/features/code/EmptySource.tsx`.

**Interfaces:** Produces `decorationsFor(frames: {line: number; kind: "crash"|"frame"}[], lineCount: number): monaco.editor.IModelDeltaDecoration[]` (drops lines > `lineCount`; hover via `escapeMarkdown`); later extended by `source_annotations`.

- [ ] Tests: line 88 crash → glyph class `gm-crash`, `aria` label "Crash site"; line beyond EOF is dropped; hover of a method named `**x**` is escaped.
- [ ] E2E with `?mock=nosources`: call stack visible; editor area shows "Connect the folder that holds this application's source code" with a button; class without source shows "No source for … in the connected folder".
- [ ] Commit `feat(code): heap gutter, code lens and honest empty states`.

### Task 2.3: Explorer and peek (needs IPC §11 items 3 and 6)

**Files:** Create `src/features/code/{Explorer,PeekZone}.tsx`; Modify `src/ipc/api.ts`, `types.ts`, `queries.ts`, `src/dev/mockIpc.ts` (mock `list_source_files`, `source_annotations`, `object_summary`, `object_fields`).

**Interfaces:** Consumes `api.listSourceFiles`, `api.sourceAnnotations`, `api.objectSummary`, `api.objectFields` with the §11 shapes.

- [ ] E2E (mock): explorer default filter shows 7 files with badges; `Alt F12` on line 88 opens a peek titled "buffer" with field `buf byte[536,870,912] 512 MB`; strings in the peek render literally.
- [ ] Commit `feat(code): explorer with heap badges and object peek`.

#### Phase 3: Story, Plain/Expert, progress

### Task 3.1: Incident story

**Files:** Create `src/features/story/{StoryView,WhatHappened,MemoryGlance,NextSteps,ThreadsGlance}.tsx`, `src/features/story/headline.ts`, `headline.test.ts`; Create `src/ui/{Tag,Cite}.tsx`.

**Interfaces:** `headline(report: Report, overview: ThreadOverview[], mode): string`; `nextSteps(report, overview): { text: string; evidence: string; source: "dump"|"ai" }[]`; `Tag` variants `fact|rule|ai` (ai = dashed `--ai`).

- [ ] Tests: crash report → Expert headline "download-worker-3 ran out of memory while ArchiveDownloader.readFully was growing a 512 MB buffer."; no crash site → "No thread was running out of memory when this dump was taken"; every next step has non-empty `evidence`.
- [ ] E2E: `Ctrl Shift M` switches Plain/Expert; Plain hides `0x` ids.
- [ ] Commit `feat(story): answer-first incident story with Plain and Expert`.

### Task 3.2: Welcome, progress and errors

**Files:** Create `src/shell/{Welcome,Progress}.tsx`, `src/ui/ErrorState.tsx`; Modify `src/ipc/api.ts` (`openDump(path, onProgress)` using a Tauri `Channel`, mock emits stages).

- [ ] E2E: `?mock=empty` shows welcome with drop zone and capture commands; opening shows stages "Reading dump → Indexing objects → …" and an early signal; a failing mock path shows an error with *Try another file* and *Copy details*, dismissable.
- [ ] Commit `feat(shell): welcome, staged progress and actionable errors`.

#### Phase 4: Engine IPC (engine team; listed so it is scheduled, not done by UI tasks)

### Task 4.1: `thread_overview` / `thread_stack` in Rust, UI switch

- [ ] Engine: implement §11 items 1–2 in `heap-core` (port the rules from `activity.ts`/`frames.ts`, read `threadStatus`/`daemon`); CLI and MCP print `summary`.
- [ ] UI: `useThreads` switches to `thread_overview` + `useThreadStack(serial)`; Task 1.1–1.3 tests stay green unchanged.

### Task 4.2: `object_summary`, `object_fields`, `histogram_page`, `search`, `source_annotations`

- [ ] Engine implements §11 items 3–6; UI replaces mock-only paths; palette uses `search`.

#### Phase 5: Memory, flow map, inspector

### Task 5.1: Paged histogram

**Files:** Create `src/features/memory/HistogramView.tsx`, `e2e/memory.spec.ts`. Uses `histogram_page` via `useInfiniteQuery` and `@tanstack/react-table` + virtual.

- [ ] E2E with mock 1,000,000 rows: first page < 300 ms, scrolling to row 900,000 shows correct names, sort by objects calls IPC with `sort.by = "objects"`, package roll-up toggles.
- [ ] Commit `feat(memory): virtual, server-paged histogram with roll-up`.

### Task 5.2: Flow map

**Files:** Create `src/features/threads/flow/{layout.ts,layout.test.ts,FlowMap.tsx,FlowTable.tsx}`.

**Interfaces:** `prefixTree(threads: ThreadInfo[], appPackages): FlowNode[]` and `layout(nodes): { id, x, y }[]` via `@dagrejs/dagre@3.1.3` (`rankdir: "LR"`, `nodesep: 24`, `ranksep: 40`).

- [ ] Tests: the mock merges `download-worker-3` and idle pool threads at "Thread pool"; edge to `ExportJob.run` has `threads: 1`; > 300 nodes collapse with a "more paths" node.
- [ ] E2E: arrow keys move focus between nodes; `Enter` on readFully opens `ArchiveDownloader.java` at 88; "Show as table" lists the same paths.
- [ ] Commit `feat(threads): flow map with table alternative`.

### Task 5.3: Object inspector drawer

- [ ] `src/features/inspector/ObjectInspector.tsx` over `object_summary/object_fields`, back stack from `selection`; E2E: open from a local, follow `buf`, `Alt ←` returns.

#### Phase 6: AI panel shell and quality gates

### Task 6.1: AI panel (off state, citations component)

- [ ] `src/shell/AiPanel.tsx` shows the four connection options when `ai_status()` is null; `src/ui/Claim.tsx` renders `{text, kind, citations[]}` with Observed/Inferred labels and `Cite` chips; react-markdown with `skipHtml` and no links/images. Test: a claim with zero citations is not rendered and logs a validation error.

### Task 6.2: Accessibility and performance gates

- [ ] `e2e/a11y.spec.ts`: axe on Story, Threads (expanded), Code, Memory, palette open, both themes: 0 serious/critical violations.
- [ ] `e2e/perf.spec.ts`: `?mock=big` expand/collapse p95 < 200 ms over 50 toggles.
- [ ] Remove the old views from `App.tsx`; `pnpm build` passes. Commit `chore(desktop): a11y and perf gates; remove legacy views`.

---

*Execution note:* tasks 0.1–3.2 and 5.x are UI-only and independent of the engine except where marked; they can run
one by one with the dev mock. Phase 4 needs the engine agent and should be scheduled with the dominator-tree work.
