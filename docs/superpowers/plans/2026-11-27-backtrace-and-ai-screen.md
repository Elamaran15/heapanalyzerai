# Backtrace View, Source Refresh and AI Screen Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Expanding a thread shows a debugger-style backtrace: each frame has its code, named variables and a
kept-alive size, and every nested value has sizes and container contents. The source folder can be added or
refreshed later. The AI screen becomes something a first-time user understands.

**Architecture:**
- The engine (`heap-core`) adds three things:
  - object-array elements;
  - collection entries (map, set and list contents);
  - a per-frame kept-alive figure.
- `code-index` adds the variables in scope at a line.
- The desktop backend joins those two into a per-frame detail, with variable names and a code snippet.
- The React Threads view renders the backtrace, and the AI screen is rebuilt as three states.

**Tech Stack:** Rust 2024 (`heap-core`, `code-index` with tree-sitter-java, Tauri 2), React + TanStack Query +
vitest + Playwright.

**Spec:** `docs/superpowers/specs/2026-11-27-backtrace-and-ai-screen-design.md`

## Global Constraints

- Every engine read is bounds-checked. A malformed record ends a page early and never panics.
- Heap text is untrusted. It is rendered as React text only: `visibleText` for names, and the existing masking
  path (`Masked`, engine `preview`/`redact`) for values. That includes element names, keys and map values.
- Every container is paged at 50 per page. No call reads a whole array or map.
- No new dependencies: tree-sitter-java via `code-index`, TanStack and lucide are already present.
- No network port. No company names from private sources or data in code, tests or docs. Never commit `*.hprof`.
- Don't run crate-wide `cargo fmt`. Run `rustfmt --edition 2024 <file>` on new files only.
- On Windows use `pnpm.cmd`, and never run vitest at the same time as cargo.
- Don't build the desktop app with plain `cargo build --release`.

## Review Focus

1. **A HashMap with a treeified bin (8 or more colliding keys):** every entry is listed once.
   → Task 2 `map_entries_walk_treeified_bins`.
2. **A malformed or cyclic `next` chain in a map:** paging stops, with no hang and no panic.
   → Task 2 `map_entries_stop_on_cycle`.
3. **Two locals of one frame where one dominates the other:** the frame figure counts the dominated one once.
   → Task 3 `frame_kept_alive_skips_dominated_local`.
4. **Two variables in scope with the same declared type:** the name is "one of: a, b", never a wrong single
   name. → Task 5 `ambiguous_types_name_both`.
5. **Offline mode on, and the user presses Check connection:** a visible message plus a working "Turn off offline
   mode" button. → Task 9 `offline_check_shows_turn_off`.

---

### Task 1: Object array elements

**Files:** Modify `crates/heap-core/src/lib.rs` (`array_elements`) and `crates/heap-core/src/inspect.rs`
(`fields_page`). Test in `crates/heap-core/tests/synthetic.rs`.

**Interfaces:** Produces
`HeapDump::array_elements(&self, id: u64, offset: usize, limit: usize) -> Option<(usize, Vec<Field>)>`.
`object_fields` on an object array returns `[i]` rows with `total` = the array length.

- [x] Step 1: `object_fields_window_total_and_value_kinds` asserts that `Object[2]` gives `[0]`→0xD01 and
  `[1]`→null, paged. RED: left 0, right 2.
- [x] Step 2: implement. GREEN.
- [ ] Step 3: commit `fix(engine): object arrays list their elements`.

### Task 2: Collection entries

**Files:**
- Create `crates/heap-core/src/collections.rs`.
- Modify `crates/heap-core/src/lib.rs` (`mod collections;`) and `crates/heap-core/src/inspect.rs`, to share the
  value-to-view conversion.
- Tests go in `collections.rs`, as a `#[cfg(test)]` module using `retention::testdump::DumpBuilder`.

**Interfaces:** Produces:
```rust
pub struct EntryView { pub index: usize, pub key: Option<FieldValue>, pub value: FieldValue }
pub struct EntryPage { pub kind: CollectionKind, pub total: usize, pub entries: Vec<EntryView> }
pub enum CollectionKind { Map, Set, List }   // serde snake_case
impl HeapDump { pub fn collection_page(&self, id: u64, offset: usize, limit: usize) -> Option<EntryPage> }
```
- `None` means the object is not a supported collection.
- Map and Set use `java.util.HashMap`, `LinkedHashMap`, `Hashtable` and
  `java.util.concurrent.ConcurrentHashMap`. They walk `table` bins, then `next`. A `TreeBin` bin follows
  `first`. A `ForwardingNode` is skipped. Values come from `value`, or `val` for a CHM node.
- `HashSet` and `LinkedHashSet` read their `map` field's keys, so `key` is `None` and `value` is the element.
- `ArrayList` reads `elementData[0..size)`.
- `total` is `size` (HashMap/ArrayList), `count` (Hashtable) or `baseCount` (CHM).
- Each chain stops after 100,000 steps, or when a node repeats within that chain.
- `FieldValue` is built by the same function that `fields_page` uses, with the field name `"key"` or `"value"`,
  so masking applies.

- [ ] Step 1, tests:
  - `map_entries_page_keys_and_values`: a 3-entry HashMap gives `total` 3, page (1,1) has 1 entry, and keys and
    values are refs.
  - `map_entries_walk_treeified_bins`: 9 nodes in one bin, linked by `next`, all listed.
  - `map_entries_stop_on_cycle`: node A's `next` is A, so the walk ends with 1 entry and no hang.
  - `set_lists_elements_without_keys`.
  - `array_list_stops_at_size`: `size` 2 over `elementData[5]` gives 2.
  - `plain_object_is_not_a_collection`: returns `None`.
- [ ] Step 2: `cargo test -p heap-core --lib collections`. RED: does not compile.
- [ ] Step 3: implement.
- [ ] Step 4: GREEN.
- [ ] Step 5: add the Tauri command
  `object_entries(id: u64, offset: usize, limit: usize) -> Cmd<Option<EntryPage>>` in
  `apps/desktop/src-tauri/src/lib.rs`, with `limit.min(500)`, and register it. Add the matching
  `api.objectEntries` and TS types in `ipc/api.ts` and `ipc/types.ts`.
- [ ] Step 6: commit `feat(engine): map, set and list contents`.

### Task 3: Frame kept-alive

**Files:** Modify `crates/heap-core/src/threads.rs` (`FrameView`, `thread_stack`). Tests go in the `threads.rs`
test module.

**Interfaces:** `FrameView.retained_bytes: Option<u64>`, which is `None` until `retention_ready()`. The TS
`FrameView` type gets `retained_bytes: number | null`.
- Rule: sum `retained_size` over the frame's distinct locals.
- Skip a local when its `immediate_dominator` chain, walked up to 10,000 steps, reaches another local of the same
  frame.

- [ ] Step 1, tests:
  - `frame_kept_alive_sums_its_locals`: two independent locals, sum.
  - `frame_kept_alive_skips_dominated_local`: local B is only reachable via local A, so the figure equals A's
    retained size.
  - `frame_kept_alive_none_before_retention`.
- [ ] Steps 2–4: RED, implement, GREEN (`cargo test -p heap-core --lib threads`).
- [ ] Step 5: commit `feat(threads): what each frame keeps alive`.

### Task 4: Variables in scope at a line

**Files:** Create `crates/code-index/src/scope.rs` and export it from `crates/code-index/src/lib.rs`.

**Interfaces:**
```rust
pub struct Var { pub name: String, pub ty: String, pub line: u32 }   // ty = declared simple type, generics stripped
pub struct MethodScope { pub is_static: bool, pub class_binary: String, pub vars: Vec<Var> }
pub fn vars_at(text: &str, line: u32) -> Option<MethodScope>         // 1-based line; None outside any method/constructor
```
- `vars` holds the parameters, plus the locals declared at or before `line` whose block contains `line`.
  Enhanced-for, catch and lambda parameters count.
- `var x = new Foo()` gives `ty` = `Foo` when the initializer is a `new`, otherwise `var`.

- [ ] Step 1, tests:
  - `params_and_locals_before_line`;
  - `local_out_of_block_is_not_in_scope`;
  - `enhanced_for_var_in_scope`;
  - `static_method_flag`;
  - `generic_type_simple_name` (`Map<String, List<Asset>>` gives `Map`);
  - `line_outside_method_is_none`.
- [ ] Steps 2–4: RED, implement, GREEN (`cargo test -p code-index scope`).
- [ ] Step 5: commit `feat(code-index): variables in scope at a line`.

### Task 5: Frame detail with names and code

**Files:**
- Create `apps/desktop/src-tauri/src/frame_detail.rs`.
- Modify `lib.rs`, to add the command, and `sources.rs`/`source_set.rs` if a read helper is needed.

**Interfaces:**
```rust
pub struct CodeSnippet { pub path: String, pub first_line: u32, pub lines: Vec<String>, pub at: u32, pub stale: bool }
pub struct FrameDetail { pub names: Vec<Option<String>>, pub is_static: Option<bool>, pub code: Option<CodeSnippet>, pub no_source: Option<String> }
pub fn name_locals(scope: &MethodScope, locals: &[Vec<String>]) -> Vec<Option<String>>
#[tauri::command] async fn frame_detail(serial: u32, frame: usize) -> Cmd<FrameDetail>
```
- `locals[i]` is that local's class chain, most specific first, as simple names. It comes from the dump's
  superclass chain, plus the app interfaces the code index knows, plus a fixed JDK list: HashMap/LinkedHashMap/
  TreeMap/ConcurrentHashMap→`Map`, ArrayList/LinkedList→`List`+`Collection`+`Iterable`, HashSet→`Set`+
  `Collection`+`Iterable`, and all→`Object`.
- Matching rule from the spec:
  1. exact simple-name match;
  2. then a supertype match;
  3. a single candidate gives its name. Several give `"one of: a, b"`, and none gives `None`.
- A non-static frame's instance of its own class is named `this`.
- The snippet is the frame line ±3. `stale` means the file's modified time is after the dump file's.
- `no_source`:
  - `"Not in your source folder: likely generated code (for example a protobuf Builder) or a library."` when
    the class can't be resolved;
  - `"No source folder connected."` when none is connected.

- [ ] Step 1, tests (unit, in `frame_detail.rs`):
  - `exact_type_names_local`;
  - `interface_type_names_local` (`Map assets` with a HashMap local gives `assets`);
  - `ambiguous_types_name_both`;
  - `unmatched_local_has_no_name`;
  - `this_for_instance_method`.
- [ ] Steps 2–4: RED, implement, GREEN (`cargo test -p heap-analyzer-desktop frame_detail`, or whatever the
  crate is called in `Cargo.toml`).
- [ ] Step 5: add `api.frameDetail` and its types.
- [ ] Step 6: commit `feat(desktop): frame names and code from your source`.

### Task 6: Value tree with sizes and containers

**Files:**
- Modify `apps/desktop/src/features/values/ValueTree.tsx` and `values.css`.
- Test in a new `features/values/ValueTree.test.tsx`.

**Interfaces:** The table gains **Own** and **Kept alive** columns:
- own comes from `ObjectSummary.shallow_bytes`;
- kept alive comes from `api.retainedSizes(refs)` for each page, `"—"` when null or not yet ready.

On expand:
- the tree tries `api.objectEntries`;
- when that returns a page, it renders entries as `key → value` (or `[i]` → value), each side through
  `ValueCell`, with the value side expandable;
- a "Raw fields" toggle switches to `objectFields`.

- [ ] Step 1, tests:
  - `nested_rows_show_own_and_kept_alive`;
  - `map_opens_as_entries_with_raw_toggle`;
  - `array_shows_elements_not_no_fields`;
  - `sizes_dash_before_retention`;
  - `hostile_key_stays_text`.
- [ ] Steps 2–4: RED, implement, GREEN (`pnpm.cmd exec vitest run src/features/values`).
- [ ] Step 5: commit `feat(ui): sizes at every level and container contents`.

### Task 7: Backtrace in the Threads view

**Files:**
- Modify `features/threads/CallTree.tsx`, `LocalsTable.tsx`, `threads.css` and `ipc/queries.ts`
  (`useFrameDetail`).
- Tests in `CallTree.test.tsx`, `LocalsTable.test.tsx`, plus `e2e/threads.spec.ts` with the mock in
  `dev/mockIpc.ts`.

**Interfaces:**
- An app frame row shows `Class.method :line` and `Kept alive X`.
- When open, it shows the code snippet (the `►` line marked, `stale` note), then the variables table, using the
  Task 6 columns, with names from `FrameDetail.names` and type shown as `name : Type`. Then an **Open file**
  button, which uses the existing open-frame callback.
- Header note: "Numbers and flags held directly by a method are not in heap dumps."
- `no_source` text sits in place of the snippet.
- `useFrameDetail(dump, serial, frame)` has query key `["frame-detail", dump, serial, frame]`.

- [ ] Step 1, tests:
  - `frame_row_shows_kept_alive`;
  - `open_frame_shows_code_and_marks_line`;
  - `variables_named_from_source`;
  - `no_source_message_once`;
  - e2e: `a thread opens into code, named variables and sizes`.
- [ ] Steps 2–4: RED, implement, GREEN.
- [ ] Step 5: commit `feat(ui): threads open as a backtrace`.

### Task 8: Source mode, refresh, finding link and Code page fixes

**Files:**
- `App.tsx` (connect and refresh invalidation), `shell/TitleBar.tsx` (Refresh button), `shell/StatusBar.tsx`
  (mode text).
- `features/findings/FindingDetail.tsx` (Show in backtrace).
- `features/code/EmptySource.tsx` (single message), `features/code/CallStackPane.tsx` and its CSS
  (wrap, tooltip, draggable width).
- Tests next to each.

**Interfaces:**
- Connecting or refreshing the source invalidates `source-files`, `annotations`, `search`, `frame-detail`,
  `thread-stack` and `thread-stacks`.
- Refresh calls `api.setSourceRoot(currentRoot)`.
- Status bar: `Source: not connected` / `Source: N files`.
- **Show in backtrace** appears when the finding's evidence has `Thread{serial}` and an `Object` id that is a
  local of that thread. It navigates to the Threads view focused on `serial` with that frame opened (extend
  `NavTarget` with `frame?: number`).

- [ ] Step 1, tests:
  - `refresh_reindexes_and_invalidates_frames`;
  - `status_bar_names_source_mode`;
  - `finding_links_to_backtrace_frame`;
  - `empty_source_says_it_once`;
  - `call_stack_names_wrap_with_full_tooltip`;
  - e2e: `adding source later fills names without reopening`.
- [ ] Steps 2–4: RED, implement, GREEN.
- [ ] Step 5: commit `feat(ui): source refresh, finding-to-backtrace link, clearer code page`.

### Task 9: AI screen rebuilt

**Files:**
- Rewrite `features/ai/AiConnections.tsx` → `AiSetup.tsx` (state A) and `ConnectionCheck.tsx` (state B).
- `shell/AiPanel.tsx` decides the state.
- `features/ai/aiStatus.ts` maps a probe result to plain text.
- `features/ai/Chat.tsx` gets suggested questions.
- Remove `WhereFactsGo.tsx`.
- Update `shell/AiPanel*.test.tsx` and add `AiSetup.test.tsx` and `ConnectionCheck.test.tsx`; update
  `e2e/ai.spec.ts`.

**Interfaces:** The states are defined by the spec's AI section, with this exact copy:
- intro "AI can explain the findings and answer questions about this dump. Everything works without it.";
- question "How do you want to connect?";
- options "Claude Code or Codex you already use", "An API key (Anthropic, OpenAI or compatible)" and
  "A model on this computer (Ollama)";
- "For developers: connect your own agent over MCP", collapsed, and holding the Gemini note.

Other behaviour:
- `checkText(c: Connection, offline: boolean, cliFound: boolean): { ok: boolean; text: string }` gives "Working"
  and so on, and maps `probe_note` and errors containing 401/403/429/"not found".
- The offline line has a button that calls `api.setOffline(false)` and invalidates `privacy`, `ai-status` and
  `ai-connections`.
- Model and price fields move under `<details>Advanced</details>`.
- Ready strip: `Connected: {label} · {whereItGoes} · [Change]`.
- `suggestedQuestions(findings: FindingReport[]): string[]` returns up to 4 questions built from finding titles
  (text only).

- [ ] Step 1, tests:
  - `first_view_offers_three_plain_choices`;
  - `detected_cli_is_marked_found`;
  - `offline_check_shows_turn_off`, where pressing it calls `setOffline(false)`;
  - `check_always_shows_a_result`;
  - `gemini_note_only_in_developer_section`;
  - `ready_state_puts_chat_first_with_suggestions`;
  - e2e `ai.spec.ts` updated, with axe.
- [ ] Steps 2–4: RED, implement, GREEN.
- [ ] Step 5: commit `feat(ui): an AI screen a first-time user understands`.

### Task 10: Full gate

- [ ] `cargo test --workspace`, `pnpm.cmd exec tsc --noEmit`, the full vitest run and the full Playwright run,
  one at a time.
- [ ] Browser check at 800x600 and 1280x800 in the mock: the backtrace, the AI states and the Code page.
- [ ] Commit any fixes. The branch is ready for review.
