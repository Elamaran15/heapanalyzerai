# Backtrace view, source refresh and AI screen

Status: approved by the user ("create one plan … and start coding"), 2026-11-27. The user skipped further
questions, so the calls marked *(our call)* are ours.

## Why

The user tested a real 1.4 GB dump at work. The core promise of the app failed:
- A thread's frames, code and values were in separate places, and some were broken.
- You could not open an `Object[10,000]`, since it showed "No fields".
- Rows below the top level had no sizes.
- Classes that have no source showed a broken message.
- The AI screen confused them: Test seemed to do nothing, and the subscription option showed an unrelated
  Gemini note.

What they want, in their words: "if I expand the thread I should be able to expand along with the code flow
and the values passed over those methods and their variables, like backtracing with the code base". They also
want the size at every level: per frame, per variable, per map entry.

## Goals

1. **The Threads view is a backtrace.** Each thread row opens into its frames, read from `main` down to where it
   stopped. Each frame opens to show:
   - a few lines of code around its line, with the stopped-at line marked, when source is connected;
   - its variables, with names when source is connected;
   - the frame's own **kept alive** figure.
2. **Every level of a value has Own and Kept alive sizes.** This covers fields, array elements and collection
   entries.
3. **Containers open properly.**
   - Object arrays list their elements as `[i]`, page by page.
   - `HashMap`, `LinkedHashMap`, `ConcurrentHashMap`, `Hashtable` and `HashSet` show their entries
     (`key → value`, or the elements for a set), page by page.
   - `ArrayList` shows its elements `[0..size)`.
   - A "raw fields" switch shows the real internals.
4. **Two modes, one refresh.**
   - Dump only: everything works, with types instead of variable names, and frames say "no source connected".
   - Dump + source: names, code lines and code links.
   - Connecting or changing the source folder re-runs the source pass with no reopen. A **Refresh** button in the
     title bar re-indexes the folder (files may have changed) and re-runs the source pass.
   - The status bar says which mode is on: "Source: not connected" or "Source: 2,938 files".
5. **A finding points at code.** A finding whose evidence has a thread local ("piles up in a local variable of
   X.m") gets a **Show in backtrace** button. It opens that thread, opens that frame and scrolls to the variable.
6. **Missing source is explained clearly.** For a class not in the folder:
   - say it once: "Not in your source folder: likely generated code (for example a protobuf `Builder`) or a
     library";
   - fix the doubled "No source for X: No source for X" message.
7. **The Code page call stack is readable.** Frame rows show `Class.method` with the line. The full name is in a
   tooltip. The pane can be dragged wider, and long names wrap rather than needing a sideways scroll.
8. **The AI screen is redesigned for a first-time user.** It is our own design. HeapLens was studied only for how
   it paces setup (one choice, one credential, one test, then ask), never copied.

## Non-goals

- No new findings or detectors. Findings are not re-ranked using source.
- Primitive locals (`int i`) are not in an HPROF dump, so they can't be shown. The UI says so once in the
  variables header ("Numbers and flags held directly by a method are not in heap dumps").
- No remote or office-laptop access.

## Anti-goals

- Any heap text rendered as HTML. Masking still applies to every new row: elements, entries, names.
- Reading a whole 10M-element array or a huge map in one call. Every container is paged (50 per page).
- A frame figure that counts the same object in two frames.

## The backtrace in detail

```
▾ main                                     1.2 GB kept alive
  ▾ #3 EntityUpdateHelper.fetchAssets  :778          Kept alive 1.2 GB   [Open file]
       776 │  for (Asset a : page) {
     ► 778 │      assets.put(a.getId(), a);
       779 │  }
       Variables                         Own     Kept alive
       ▾ assets : HashMap  4,061 entries 48 B    1.2 GB
          ▾ "a-1f3…" → Asset              32 B    612 KB
       ▸ page : ArrayList  500           24 B    41 KB
  ▸ #2 EntityUpdateApp.handleEvents  :204            Kept alive 712 B
```

**Frame kept alive** *(our call)*: the sum of the retained sizes of the frame's locals, skipping any local that
another local of the same frame already dominates.
- Dominator subtrees don't overlap, so nothing is counted twice.
- An object shared by two frames sits under the thread, not under either frame.
- It shows "—" until retention is built, then fills in, like the thread figure does today.

**Variable names** *(our call)*: the engine knows each local's object but not its name. With source, the code
index parses the frame's method and collects what is in scope at the frame's line: parameters, locals declared
before the line, and `this` for instance methods. It then matches by type:
1. the object's class simple name equals the declared type's simple name;
2. otherwise the declared type is a supertype or interface of the object's class, using the code index's
   hierarchy for app types plus a fixed JDK list (`Map`, `List`, `Set`, `Collection`, `Iterable`, `Object`, …);
3. exactly one candidate gives the name. Several candidates give "one of: a, b" (honest, not guessed), and none
   gives the type only.

The frame's own class instance is `this` when the method is not static.

**Code lines**: three lines either side of the frame's line, read-only, from the connected source. A source file
newer than the dump gets a note *(our call)*: "This file changed after the dump was taken; lines may have moved".

## AI screen in detail (our own design)

The page has three states, decided by the active connection:

**A. Not set up** (default):
```
AI assistant
AI can explain the findings and answer questions about this dump. Everything works without it.

How do you want to connect?
 ( ) Claude Code or Codex you already use      ← "Found on this computer" when detected
 ( ) An API key (Anthropic, OpenAI or compatible)
 ( ) A model on this computer (Ollama)          ← "Nothing leaves this computer"
     Where your data goes: <one line for the selected option>
[ Continue ]

▸ For developers: connect your own agent over MCP
```

**B. Set up, not yet working**: a short checklist with one action per line.
```
Claude Code
  ✓ Installed (C:\…\claude.exe)
  ✗ Offline mode is on — AI cannot send anything.   [Turn off offline mode]
  • Not checked yet                                  [Check connection]
[ Change ]  [ Remove ]
```
- **Check connection** always shows a result in plain words: "Working", "Key rejected — check it or create a new
  one", "Usage limit reached — try later", "Claude Code not found — install it and sign in",
  "Offline mode is on".
- It never ends silently. While offline, the button is replaced by "Turn off offline mode", which works right
  there, not "in the status bar".

**C. Ready**: the chat comes first.
- A small strip at the top: "Connected: Claude Code · Data goes to Anthropic through Claude Code · [Change]".
- **Review findings with AI**, with the budget line.
- Chat with 3–4 suggested questions built from this dump's findings, for example "Why does main keep 1.2 GB
  alive?".

Removed from the first view:
- the "Where may facts from the dump go?" three-card question (folded into each option's one-line note);
- the Gemini note (moved into the developers section);
- model and price fields, which go under "Advanced" in the API-key form.

## Constraints

- Every engine read is bounds-checked; a malformed record ends the page, never panics.
- Heap text is untrusted. React text only, `visibleText` for names and the masking path for values. MCP output is
  unchanged.
- Permissive licences only. The work uses what is already present (tree-sitter-java via `code-index`,
  TanStack, lucide).
- No network port.
- Tests come first, as RED then GREEN: engine tests in `heap-core`, parser tests in `code-index`, vitest for the
  UI, Playwright for the flows.

## Approaches considered

- **A. The Threads view becomes the backtrace (picked).** Everything is in the place the user expands, with an
  "Open file" button to the Code page.
- **B. The Code page becomes a debugger (call stack, code, variables).** More room for code, but it splits the
  flow across two views, and that page held most of the breakage.
- AI screen: either polish the current cards, or rebuild around one choice, one check, then ask. We rebuild,
  because the user said a common user can't understand the current page.

## Left to the builder

- Exact CSS and spacing.
- Which suggested questions to generate.
- Error-text mapping for providers beyond 401/403/429/not-found.
