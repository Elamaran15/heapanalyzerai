# Phase 2a Correctness Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** "Your code" is right with or without sources, the user can correct it, and a dump without a crash thread gets a story naming what holds the memory.

**Architecture:** heap-core infers app packages while skipping a built-in library list, and accepts a desktop-provided list that replaces the inference. The desktop computes that list from a user setting (privacy settings) or the connected sources, pushes it after opening a dump and after any source change, and exposes it to the Sources panel. The story's no-crash path uses the existing `dominators` and `findings` queries.

**Tech Stack:** Rust 2024 (heap-core, privacy, Tauri backend), React 19 + TypeScript, vitest, Playwright + axe.

**Spec:** `docs/superpowers/specs/2026-11-23-phase2a-correctness-design.md`

## Global Constraints

- Precedence: user setting (non-empty) > connected sources > inference.
- Inference no longer skips `org.*`; it skips JDK classes and `LIBRARY_PREFIXES`, matched on whole package segments.
- The CLI and MCP server always use inference.
- Class names and finding titles are dump text: shown only through existing escaping, never as HTML.
- No new dependencies. Old settings files without `app_packages` still load.
- Copy (exact):
  - Sources line: `Your code: {packages}` with `(from your sources)`, `(guessed: connect sources or change this)` or `(set by you)`; buttons `Change`, `Save`, `Use automatic`.
  - No-crash headline: `No thread ran out of memory. The biggest holder is {Class}, keeping {pct}% of the heap alive.`; before analysis has finished: `No thread ran out of memory when this dump was taken.`
  - No-crash step 1: `Look at {Class}: it keeps {size} alive.`, evidence `Largest retained size in the dump`. Step 2: `Then {finding title}`. Step 3: the existing capture tip.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. Sources connected after a dump is open: the frames are re-labelled, and threads, story and code views stop showing the old labels (test in Task 3).
2. A setting with spaces, empty entries or invalid text (`com..x`, `1abc`, `a b`): it is trimmed, empties are dropped, invalid text is refused with a message, and nothing is saved (test in Task 2).
3. A source set whose files are all in the default package, or outside `src/main/java`: no empty-string package is produced, and inference is used instead (test in Task 3).
4. A dump where every stack is JDK or library code: inference returns no packages, and nothing is labelled app (test in Task 1).
5. A no-crash dump whose top dominator is a class mirror or a `byte[]`: the headline still names it plainly via the short class name (test in Task 5).

---

### Task 1: Inference that knows libraries, and a replaceable package list (heap-core)

**Files:**
- Modify: `crates/heap-core/src/threads.rs` (`infer_app_packages`, `app_packages`, tests near line 962), `crates/heap-core/src/lib.rs:57,228` (field type)

**Interfaces:**
- Produces:
  - `pub const LIBRARY_PREFIXES: &[&str]` (the spec's list plus close peers, about 60 entries);
  - `pub fn infer_app_packages<'a>(classes: impl Iterator<Item = &'a str>) -> Vec<String>` (same signature);
  - `impl HeapDump { pub fn set_app_packages(&self, pkgs: Option<Vec<String>>) }`;
  - `impl HeapDump { pub fn app_packages_in_use(&self) -> Vec<String> }`, for the desktop's "guessed" display;
  - the field becomes `app_packages: std::sync::RwLock<Option<Vec<String>>>`, holding the override or the cached inference.

- [ ] **Step 1: Write failing tests** in threads.rs tests:
  - `org_packages_can_be_app_code`: `["org.acme.shop.A", "org.acme.shop.B"]` gives `["org.acme.shop"]`;
  - `known_libraries_are_not_app_code`: `["com.fasterxml.jackson.databind.X", "io.netty.channel.Y", "com.example.shop.Z"]` gives `["com.example.shop"]`;
  - `library_prefixes_match_whole_segments`: `["com.googlex.app.A"]` gives `["com.googlex.app"]`;
  - `only_library_and_jdk_frames_give_no_app_packages` (Review Focus 4): `["java.util.X", "org.springframework.web.Y"]` gives `[]`;
  - `set_app_packages_relabels_frames`: on a `testdump` dump with a thread whose frame class is `com/a/Job`, the origin is App by inference. After `set_app_packages(Some(vec!["org.other".into()]))` it is Lib. After `set_app_packages(None)` it is App again. Check via `thread_stack(serial).frames[0].origin`.
  - Rename the existing `app_packages_are_common_prefixes_skipping_jdk_and_org` to `..._skipping_jdk`, and drop its `org.foo.Y` expectation into `known_libraries_...` only if `org.foo` is not in the list (it is not, so `org.foo` now shows up). Update the expected value to `["com.example.shop", "org.foo"]`.
- [ ] **Step 2: Run** `cargo test -p heap-core threads` — Expected: FAIL.
- [ ] **Step 3: Implement.** Skip a class if it is JDK, or its name equals a prefix or starts with `prefix + "."`. `app_packages()` returns the override if set, else infers once and caches. `set_app_packages` replaces the cache (`None` clears it, so the next read re-infers).
- [ ] **Step 4: Run** `cargo test -p heap-core` — Expected: PASS.
- [ ] **Step 5: Commit** `fix(engine): your code vs library code — org.* allowed, known libraries skipped, list replaceable`.

### Task 2: The user's package setting (privacy)

**Files:**
- Modify: `crates/privacy/src/settings.rs`

**Interfaces:**
- Produces:
  - `Settings { ..., #[serde(default)] pub app_packages: Vec<String> }`;
  - `pub fn clean_packages(raw: &[String]) -> Result<Vec<String>, String>`. It trims, drops empties, de-duplicates, and checks every entry is a Java package name: segments `[A-Za-z_$][A-Za-z0-9_$]*` separated by single dots. The error says which entry is invalid.

- [ ] **Step 1: Write failing tests:**
  - `old_settings_without_app_packages_load`;
  - `clean_packages_trims_and_drops_empties`: `[" com.acme ", "", "com.acme"]` gives `["com.acme"]`;
  - `clean_packages_refuses_invalid_text` (Review Focus 2): each of `"com..x"`, `"1abc"`, `"a b"`, `"com.acme."` is an `Err` naming that entry.
- [ ] **Step 2: Run** `cargo test -p privacy settings` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p privacy` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(privacy): a saved "my code is in these packages" setting`.

### Task 3: Desktop computes and pushes the list

**Files:**
- Modify: `apps/desktop/src-tauri/src/sources.rs` (`SourceIndex::packages`), `src/source_set.rs` (`SourceSet::packages`), `src/lib.rs` (open_dump, `mutate`, two new commands, handler list)

**Interfaces:**
- Consumes: Task 1 `set_app_packages`, `app_packages_in_use`; Task 2 `Settings.app_packages`, `clean_packages`.
- Produces:
  - `SourceIndex::packages(&self) -> BTreeSet<String>`: the package of each `.java` file's class via `class_of`; files in the default package are skipped;
  - `SourceSet::packages(&self) -> BTreeSet<String>`: the union over its indexes;
  - `fn effective_packages(setting: &[String], sources: Option<&SourceSet>) -> (Option<Vec<String>>, &'static str)`: returns `(Some(setting), "setting")`, else `(Some(sources), "sources")` when non-empty, else `(None, "guessed")`;
  - `fn apply_app_packages(state: &AppState)`: computes and calls `dump.set_app_packages`; called at the end of a successful `open_dump` and after every `mutate`;
  - command `app_packages(state) -> AppPackages { packages: Vec<String>, source: String }`, where `packages` is `dump.app_packages_in_use()` when guessed;
  - command `set_app_packages_setting(packages: Vec<String>, state) -> Cmd<AppPackages>`: runs `clean_packages`, saves settings, applies, returns the new state.

- [ ] **Step 1: Write failing tests:**
  - `effective_packages_precedence`: a setting beats sources; empty setting plus sources gives sources; neither gives `(None, "guessed")`;
  - `source_packages_skip_the_default_package` (Review Focus 3): an index over a temp dir with `src/main/java/com/acme/A.java` and `src/main/java/B.java` gives `{"com.acme"}`; an index with only `B.java` gives `{}`, and so `"guessed"`.
- [ ] **Step 2: Run** `cargo test -p heap-analyzer-ai` — Expected: FAIL.
- [ ] **Step 3: Implement**, and register both commands in `generate_handler!`.
- [ ] **Step 4: Run** `cargo test -p heap-analyzer-ai` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): your code comes from your setting or your sources`.

Review Focus 1 (re-labelling after sources connect) is covered by Task 1's `set_app_packages_relabels_frames` plus Task 4's e2e. The UI side relies on the existing query invalidation when sources change; Task 4 asserts the call-stack origin updates.

### Task 4: The Sources line and its Change flow (UI)

**Files:**
- Modify: `apps/desktop/src/ipc/api.ts`, `src/ipc/types.ts`, `src/shell/Sources.tsx`, `src/dev/mockIpc.ts`
- Test: `src/shell/Sources.test.tsx`, `e2e/sources.spec.ts`

**Interfaces:**
- Consumes: the Task 3 commands.
- Produces:
  - `api.appPackages(): Promise<AppPackages>`, `api.setAppPackages(p: string[]): Promise<AppPackages>`;
  - `interface AppPackages { packages: string[]; source: "setting" | "sources" | "guessed" }`;
  - query key `["app-packages", dump]`. Invalidate it, plus the thread, stack, overview and story queries, after Save, after Use automatic, and after any source change.

- [ ] **Step 1: Write failing tests** (vitest):
  - each of the three source values renders its exact label;
  - Change shows a text box pre-filled with the packages, comma-separated;
  - Save calls `setAppPackages(["com.acme","org.acme"])` for input `" com.acme, org.acme "`;
  - Use automatic calls `setAppPackages([])`;
  - a rejected save shows the backend's message in `role="alert"` and keeps the box open.

  e2e: open the Sources panel in the mock, change the packages, and see the Threads view origin of a mock frame flip from app to library. Then run an axe scan with no serious or critical violations.
- [ ] **Step 2: Run** vitest for the file and the new e2e — Expected: FAIL.
- [ ] **Step 3: Implement**, following the panel's existing styles. The mock keeps a module-level packages state and changes the frame origins it returns accordingly.
- [ ] **Step 4: Run** `pnpm.cmd --dir apps/desktop build`, vitest, and the e2e file — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): see and correct which packages are your code`.

### Task 5: A story without a crash thread (UI)

**Files:**
- Modify: `apps/desktop/src/features/story/headline.ts`, `StoryView.tsx` (fetch the top dominator and findings when `crash_site` is null), `src/dev/mockIpc.ts` (a `?mock=nocrash` mode)
- Test: `src/features/story/headline.test.ts`, `e2e/story.spec.ts` (or the existing story e2e file)

**Interfaces:**
- Consumes: existing `api.dominators(null, 0, 1)`, `useFindings`.
- Produces:
  - `headline(report, overview, mode, opts & { topHolder?: { cls: string; pct: number } })`;
  - `nextSteps(report, overview, extra?: { topHolder?: { cls: string; size: string; id: number }; topFinding?: { title: string; id: string } })`;
  - each `NextStep` gains an optional `target?: NavTarget` for the links.

- [ ] **Step 1: Write failing tests:**
  - `headline` with no crash and `topHolder {cls:"PriceRuleRepository", pct:38}` returns the exact copy, in both modes; without `topHolder` it returns the before-analysis copy;
  - `nextSteps` with no crash gives `[look at holder (target {object:id}), then finding (target {finding:id}), capture tip]`; without a finding it gives `[holder, tip]`;
  - Review Focus 5: a holder class `[B` or a mirror `java.lang.Class` passes through the existing short-name rule (`byte[]`, `Class`);
  - e2e on `?mock=nocrash`: the headline is shown, the first step's link opens the inspector, and an axe scan is clean.
- [ ] **Step 2: Run** vitest and the e2e — Expected: FAIL.
- [ ] **Step 3: Implement.** Compute the percentage from `report.summary.shallow_bytes`, as the existing code does. Use `shortType` from `features/values/describe` for the class.
- [ ] **Step 4: Run** the full gate: `cargo test --workspace`, `pnpm.cmd --dir apps/desktop build`, vitest, `npx playwright test` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(story): name what holds the memory when no thread crashed`.
