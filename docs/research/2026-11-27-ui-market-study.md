# UI market study: how other memory tools present the same jobs

Date: 2026-11-27. Sources: public documentation pages only (listed at the end). No code, text, icons or
colours were copied; each row records an idea, and our own version is designed in
`docs/superpowers/specs/2026-11-27-ui-redesign-design.md`.

Tools: Eclipse MAT, VisualVM, JProfiler, YourKit, IntelliJ IDEA (debugger memory view and profiler),
HeapHero, HeapLens, Android Studio memory profiler, Chrome DevTools heap snapshots, and AI explainers
in IDEs (JetBrains AI Assistant "explain exception").

## 1. First screen after opening a dump

| Tool | What works | What confuses | Idea worth adapting |
|---|---|---|---|
| Eclipse MAT | Overview with dump size, counts of classes / objects / loaders and a chart of the biggest objects; one click to the leak report. | The chart is of *objects*, not causes; it often shows class loaders or caches that are not the leak. A first-time user must pick a report from a wizard. | Put the most likely cause first, and say plainly when the top holder is infrastructure (class loader) rather than the leak. |
| VisualVM | Summary opens on environment and system properties, which answers "which JVM, which flags". | Nothing on the summary says what went wrong; the user has to know to open Classes or Instances. | Keep dump facts (JVM, size, time) in a small side card, never as the headline. |
| HeapLens | Overview with heap statistics and a treemap of the largest objects; tabs lead on to suspects. | Treemaps of retained size are hard to read without knowing what "retained" means. | One sentence verdict at the top, the visual underneath. |
| Android Studio | Opens straight on the class list with a heap selector and a "leaks only" filter. | Columns (Shallow / Retained / Native) are unexplained in the table itself. | Offer a filter that hides library classes by default but can be switched off. |
| Chrome DevTools | Summary groups by constructor with Distance / Shallow / Retained columns; docs define each column in one line. | Four views (Summary, Comparison, Containment, Statistics) with no hint of which to use first. | Define every size column once, in one line, where it appears (tooltip or glossary link). |

## 2. Leak suspects / findings list

| Tool | What works | What confuses | Idea worth adapting |
|---|---|---|---|
| Eclipse MAT | Leak Suspects report: a numbered "problem suspect" paragraph naming the holder, its share of the heap and the accumulation point, with keywords to search for. | Suspects are paragraphs, not a table; several suspects can read alike; the class loader suspect is common noise. | Each finding names the holder *and* what makes it different (thread name, field), so two findings never read the same. |
| YourKit | Inspections are grouped (waste, possible leaks, oddities) and each states the problem and a fix. | Long inspection list; it is not clear which ones ran or found nothing. | Show which detectors did not finish, and say "nothing found" for the rest. We already show the first; keep it. |
| HeapHero | Report sections lead with "% of memory wasted" and name the code path creating duplicates. | Marketing-style totals ("65% wasted") can overstate. | A severity chip plus a size; never a single scary total. |
| JProfiler | Inspections create groups that can be revisited from a history. | Every action builds a new "object set"; the history is a flat list. | Breadcrumbs back to where you came from (we have tabs and breadcrumbs; keep them). |

## 3. Dominator tree and retained sizes

| Tool | What works | What confuses | Idea worth adapting |
|---|---|---|---|
| Eclipse MAT | Dominator tree sorted by retained heap; group by class loader / package. | Identical rows (e.g. many `Thread` objects) cannot be told apart without opening each. | Show a short distinguishing name on the row (thread name, field) when the engine has one. |
| JProfiler | Explains retained vs deep size clearly; biggest-objects view with a cutoff. | Estimated vs exact retained size differs between views. | Say once that sizes are exact (ours are), and never hint at "coming soon" for things that already work. |
| Chrome DevTools | Retainers pane under the table updates on selection; "ignore this retainer" reveals the next path. | Distance column is jargon. | Keep "why is it alive" next to the size, not on another screen. |
| Android Studio | Retained Size column per class and per instance; depth shown. | "Depth" is unexplained. | Same as Chrome: one-line definitions. |

## 4. Threads with stack frames and locals

| Tool | What works | What confuses | Idea worth adapting |
|---|---|---|---|
| Eclipse MAT | Thread overview with a "largest local retained" column, so the thread holding memory sorts to the top; frames expand into locals. | Retained size of frames must be calculated by hand; frames-as-objects is a parser option. | Sort / mark the thread that holds the most memory, and expand frames inline. We do this; keep it. |
| VisualVM | Threads view shows stacks; locals show as references. | No grouping of library frames, so app frames are lost in 60-line stacks. | Fold library frames, but **never** hide the frame the user asked to see; open its group on arrival. |
| IntelliJ IDEA | Debugger frames list with variables panel beside it; library frames can be folded and the fold says how many. | Folded groups use a generic label. | A fold label must describe the frames inside it, or fall back to a neutral "library code"; never guess a purpose from one frame. |

## 5. From an object or frame to source code

| Tool | What works | What confuses | Idea worth adapting |
|---|---|---|---|
| Android Studio | Right-click a field or reference to jump to the line in source. | Only works for project classes. | When a class is not in your sources, say *why* in terms of where it comes from (JDK, a library, generated). |
| HeapLens | Source tab maps classes to workspace files; skips JDK prefixes on purpose. | The user is not told that a JDK class will never be found. | Recognise JDK classes and say "part of the Java runtime, not in your source folder"; reserve "generated code" for names that look generated. |
| IntelliJ profiler | Clicking a frame opens its source in the editor. | Nothing. | Keep one click from frame to code. |

## 6. Collection contents

| Tool | What works | What confuses | Idea worth adapting |
|---|---|---|---|
| Eclipse MAT | Collection queries (fill ratio, group by size); "extract list / map entries". | Hidden in menus. | Show element count and a paged list in place. |
| YourKit | Inspections for empty / sparse collections and duplicate strings. | Separate tab from the object itself. | Page in bigger steps when the list is long (hundreds, not tens). |
| IntelliJ debugger | Collections render as lists with "N elements" and lazy paging. | Paging steps are small. | Same: count first, bigger pages. |

## 7. AI or assistant setup

| Tool | What works | What confuses | Idea worth adapting |
|---|---|---|---|
| JetBrains AI Assistant | "Explain with AI" sits on the exception itself; one click opens a chat with the context already in it. | Requires an account / licence step before the first answer. | After connecting, show the very next action ("Ask about this crash") instead of only a status line. |
| HeapLens | Bring your own key or a local model (Ollama); suggested questions run against the dump; MCP tools for external agents. | The quick start does not say what happens after the provider is set, and MCP setup has no copyable snippet. | Copy buttons on every command; plain-language headings ("Use your own AI agent") instead of protocol names. |
| AI debuggers generally | Show which data is sent before it goes. | Silent success on a bad key. | A connection is "connected" only after a real check; an empty key is refused at the form. |

## Top findings

1. Lead with the cause, not the biggest object; class loaders are noise in a headline (MAT, HeapLens).
2. Never hide the frame the user navigated to inside a collapsed group (VisualVM, IntelliJ).
3. Fold labels describe what is folded, or stay neutral (IntelliJ).
4. Define every size term once where it is shown, and never promise features that already exist (Chrome DevTools, JProfiler).
5. Say why a class has no source: JDK, library, or generated (HeapLens, Android Studio).
6. Two findings must never read the same; carry a distinguishing name (MAT).
7. Page long collections in hundreds (IntelliJ, MAT).
8. After AI setup, show the next action and refuse empty keys; copy buttons on commands (JetBrains AI, HeapLens).
9. Dump facts belong in a side card; an on-demand dump is normal, not an error (VisualVM).

## Sources

- Eclipse MAT basic tutorial: https://help.eclipse.org/latest/topic/org.eclipse.mat.ui.help/gettingstarted/basictutorial.html
- Eclipse MAT threads: https://help.eclipse.org/latest/topic/org.eclipse.mat.ui.help/tasks/analyzingthreads.html
- Chrome DevTools heap snapshots: https://developer.chrome.com/docs/devtools/memory-problems/heap-snapshots
- Android Studio memory profiler: https://developer.android.com/studio/profile/memory-profiler
- IntelliJ IDEA memory view: https://www.jetbrains.com/help/idea/analyze-objects-in-the-jvm-heap.html
- IntelliJ profiler report: https://www.jetbrains.com/help/idea/read-the-profiling-report.html
- JProfiler heap walker: https://www.ej-technologies.com/resources/jprofiler/help/doc/main/heapWalker.html
- YourKit memory inspections: https://www.yourkit.com/docs/java-profiler/latest/help/inspections_mem.jsp
- VisualVM heap dump: https://visualvm.github.io/docs/heapdump.html
- HeapLens: https://dev.to/sachinkg12/heaplens-analyze-java-heap-dumps-inside-vs-code-with-ai-o9l and https://sachinkg12.github.io/heaplens/docs/tabs-guide/source-tab
- HeapHero waste categories: https://blog.gceasy.io/how-much-memory-is-my-application-wasting/
- JetBrains AI explain errors: https://jetbrains.com/guide/java/tips/explain-runtime-error-ai
