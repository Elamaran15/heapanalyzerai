# Code intelligence (sub-project I) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tree-sitter Java index with our own resolver gives every heap class, field and frame a `CodeAnchor` (or an unresolved reason), and drives labelled go-to-definition and find-references in the Code view.

**Architecture:** A new I/O-free crate `crates/code-index` parses `Entry` texts in parallel into declarations only (package, imports, types with binary names, fields, methods, lines), then answers `code_anchor`, `definition` and `references`. `sources.rs` keeps all file access and feeds the crate. Three Tauri commands expose it; the Code view, peek and Monaco providers consume it.

**Tech Stack:** Rust 2024, `tree-sitter` 0.27.x, `tree-sitter-java` 0.23.x, workspace `rayon` and `serde`; Tauri 2; React, Monaco, vitest, Playwright.

**Spec:** [docs/superpowers/specs/2026-10-30-i-code-intelligence-design.md](../specs/2026-10-30-i-code-intelligence-design.md)

## Global Constraints

- Never open, use or port anything under `tools/`. No company names from private sources anywhere.
- Licences: `tree-sitter` and `tree-sitter-java` must pass `cargo deny check licenses`; stop and report if either fails.
- The crate does no file or network I/O. Only `sources.rs` reads files, inside the chosen root, never following symlinks, files ≤ 2 MB.
- Source text is untrusted: never executed, never rendered as HTML; React text through `visibleText`, Monaco markdown through `escapeMarkdown`.
- Malformed input never panics; every lookup returns `Option`/`Result`/empty `Vec`.
- Confidence: anchors are `exact | likely` or unresolved with a reason; navigation adds `possible`. A chain takes its weakest link. Never fall back to a class line for a missing member.
- Duplicate binary names: lowest `priority` number wins (`exact`); same priority, a path containing `/src/main/` beats `/src/test/` (`likely`); otherwise unresolved `"N declarations found"`.
- Lines are 1-based. Cursor columns from the UI are 1-based UTF-16 (Monaco); the crate converts them.
- `references` stops at 1,000 hits.
- Shared files (`apps/desktop/src-tauri/src/lib.rs` handler list, `ipc/api.ts`, `ipc/types.ts`, `dev/mockIpc.ts`, root `Cargo.toml`, `.github/workflows/ci.yml`): append only, never reorder or reformat.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

**Contract additions (say so in the PR):** `CodeAnchor` gains `class_name` (the declaring type's binary name, which the UI needs to navigate), and `Target` carries `class_name` too. Unresolved carries `reason`. The roadmap §5 names are unchanged.

## Review Focus

1. **Windows CRLF files:** declaration lines must match the same file with LF. Test in Task 1.
2. **Non-ASCII text before the cursor** (e.g. `String s = "é"; foo`): the UTF-16 column must map to the right byte column. Test in Task 3.
3. **Cyclic or self `extends`** (`A extends B`, `B extends A`, from a broken repo): the superclass walk must stop and report unresolved. Test in Task 2.
4. **Generic and qualified supertypes** (`extends Base<T>`, `extends com.x.Base`): type arguments are stripped and qualified names resolve directly. Test in Task 2.
5. **Cursor on whitespace, a comment or a string literal:** definition returns nothing, not every same-named candidate. Test in Task 3.

---

### Task 1: Crate scaffold and per-file declaration extraction

**Files:**
- Create: `crates/code-index/Cargo.toml`, `crates/code-index/src/lib.rs`, `crates/code-index/src/parse.rs`
- Create: `testing/fixtures/java/src/main/java/com/example/leaks/nest/Nesting.java` and its compiled `.class` files under `testing/fixtures/java/classes/com/example/leaks/nest/`
- Modify: root `Cargo.toml` (append `"crates/code-index"` to `members`; append `code-index = { path = "crates/code-index" }`, `tree-sitter`, `tree-sitter-java` to `[workspace.dependencies]`)
- Modify: `.github/workflows/ci.yml` lines 25–26 (append `-p code-index` to the clippy and test runs)
- Test: `crates/code-index/src/parse.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Produces (crate-private, used by Task 2):
  ```rust
  pub(crate) enum TypeKind { Class, Interface, Enum, Record, Annotation, Anonymous, Local }
  pub(crate) struct TypeDecl {
      pub binary: String,          // "com.example.leaks.nest.Nesting$StaticInner", "...Nesting$1", "...Nesting$1Local"
      pub kind: TypeKind,
      pub line: u32,               // 1-based; for anonymous, the line of `new X(...) {`
      pub extends: Option<String>, // raw name as written, type args stripped; anonymous: the instantiated type
      pub fields: Vec<(String, u32)>,
      pub methods: Vec<(String, u32, u8)>, // name, line, parameter count
  }
  pub(crate) struct FileDecls { pub package: String, pub imports: Vec<String>, pub wildcards: Vec<String>, pub types: Vec<TypeDecl>, pub idents: Vec<Box<str>> /* sorted, deduped; for references */ }
  pub(crate) fn parse_file(text: &str) -> FileDecls;
  ```
  `imports` holds single-type imports (`com.a.B`); `wildcards` holds the package of `.*` imports (`com.a`). Static imports are ignored.

- [ ] **Step 1: Add the fixture.** Write `Nesting.java` exactly:
  ```java
  package com.example.leaks.nest;

  /** Nested, local and anonymous classes; the compiled .class names are the ground truth. */
  public class Nesting {
      static final Runnable FIRST = new Runnable() {
          public void run() {}
      };

      private int count;

      static class StaticInner {
          Runnable r = new Runnable() {
              public void run() {}
          };
      }

      class Inner {
          int depth;
      }

      void work() {
          class Local {
              int n;
          }
          Object o = new Object() {};
      }
  }
  ```
  Run: `javac -d testing/fixtures/java/classes testing/fixtures/java/src/main/java/com/example/leaks/nest/Nesting.java` then `ls testing/fixtures/java/classes/com/example/leaks/nest`. Record the exact `.class` names it prints; Step 2's expected list must equal them (javac decides the `$N` numbering, not this plan).

- [ ] **Step 2: Write the failing tests** in `parse.rs`:
  - `binary_names_match_javac`: `parse_file(Nesting.java)` gives exactly the binary names from Step 1's listing (without `.class`), each with the right `TypeKind`, and `Nesting$1` (or whichever javac named the `FIRST` initializer) at line 5.
  - `fixture_corpus_matches_compiled_classes`: for every `.java` under `testing/fixtures/java/src/main/java`, the union of parsed binary names equals the set of `.class` files under `testing/fixtures/java/classes` (paths turned into dotted names). Read files with `std::fs` in the test only.
  - `fields_and_extends`: `Repository.java` has field `("ownerId", 6)`; `PriceRuleRepository.java` has `extends == Some("Repository")`, fields include `ALL`, `LISTENERS`, `rules`, `snapshot`, methods include `("lookup", _, 2)`; `BoundedLru.java` has `extends == Some("LinkedHashMap")`.
  - `imports_split`: `LeakLab.java` imports include `"com.example.leaks.repo.PriceRuleRepository"` and `wildcards` is empty; `"package a; import b.*; import static c.D.e; class X {}"` gives `wildcards == ["b"]`, `imports == []`.
  - `crlf_lines_match_lf` (Review Focus 1): `Repository.java` with `\n` replaced by `\r\n` gives the same lines.
  - `malformed_keeps_partial`: `"package p; class A { int x; } class B extends {"` returns `p.A` with field `x` and does not panic; `""` and `"\u{0}\u{ffff}"` return empty `types`.

- [ ] **Step 3: Run** `cargo test -p code-index` — expect compile failure (no crate) then FAIL.

- [ ] **Step 4: Implement** `Cargo.toml` (deps: `tree-sitter.workspace`, `tree-sitter-java.workspace`, `rayon.workspace`, `serde.workspace`) and `parse_file`. Walk the tree-sitter tree recursively, carrying the enclosing binary name. Name anonymous and local classes exactly as javac's listing from Step 1 shows (which enclosing name they hang off, and which scope the counter runs over, in textual order); local classes are `<enclosing>$<N><Name>`. Also collect every `identifier`/`type_identifier` text into `idents`. Line = node start row + 1.

- [ ] **Step 5: Run** `cargo test -p code-index` — PASS. Run `cargo deny check licenses` — PASS (stop and report if tree-sitter or the grammar fails).

- [ ] **Step 6: Commit** `feat(code-index): tree-sitter declaration extraction with javac binary names`.

---

### Task 2: Index, type resolution and `code_anchor`

**Files:**
- Create: `crates/code-index/src/index.rs`, `crates/code-index/src/resolve.rs`
- Modify: `crates/code-index/src/lib.rs` (public API re-exports)
- Test: `crates/code-index/tests/anchors.rs`

**Interfaces:**
- Consumes: `parse_file`, `FileDecls`, `TypeDecl` (Task 1).
- Produces (public):
  ```rust
  pub struct Entry { pub source_id: u32, pub priority: u32, pub rel_path: String, pub text: String }
  #[derive(Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)] #[serde(rename_all = "lowercase")]
  pub enum Confidence { Possible, Likely, Exact }   // Ord: weakest first, so chains take `min`
  #[derive(Serialize, Clone, PartialEq, Debug)]
  pub struct CodeAnchor { pub path: String, pub line: u32, pub confidence: Confidence, pub source: &'static str, pub class_name: String }
  #[derive(Serialize, Clone, PartialEq, Debug)]
  pub struct Unresolved { pub reason: String }
  pub struct Index { /* files, binary-name map, simple-name map */ }
  pub fn build(entries: Vec<Entry>) -> Index;    // rayon par_iter over parse_file; texts dropped after parsing
  impl Index {
      pub fn code_anchor(&self, class: &str, member: Option<&str>) -> Result<CodeAnchor, Unresolved>;
      pub fn top_level_class(&self, path: &str) -> Option<String>; // package + file stem, from the parsed package
      pub fn len(&self) -> usize;
  }
  // crate-private, used by Task 3:
  pub(crate) fn resolve_type(&self, file: usize, name: &str) -> Vec<(usize /*file*/, usize /*type*/, Confidence)>;
  ```
  `source` is always `"repo"`.

- [ ] **Step 1: Write the failing tests** in `tests/anchors.rs`, building the index from every fixture `.java` (`source_id 0`, `priority 0`, `rel_path` relative to `testing/fixtures/java`, forward slashes):
  - `every_compiled_class_anchors`: each `.class` under `classes/` (dotted, `$` kept) gives `Ok` with a `path` ending in its outer class's `.java` and `line` equal to the parsed declaration line; top-level and named nested are `Exact`; anonymous and local are `Likely`.
  - `def_001_superclass_field`: `code_anchor("com.example.leaks.repo.PriceRuleRepository", Some("ownerId"))` → path ends `repo/Repository.java`, line 6, `class_name == "com.example.leaks.repo.Repository"`, `Exact`.
  - `own_field_and_method`: `PriceRuleRepository` + `"snapshot"` → its own line; + `"lookup"` → the method line.
  - `anonymous_inherits_outer_nothing`: `PriceRuleRepository$1` + `"rules"` is unresolved (an anonymous class's own supertype is `Runnable`; captured fields are not its members).
  - `missing_member_unresolved`: `PriceRuleRepository` + `"nope"` → `Err` with reason containing `"nope"`; never the class line.
  - `jdk_unresolved`: `java.util.HashMap` → `Err(reason == "no source for java.util.HashMap")`; `BoundedLru` + `"size"` → `Err` (walk reaches JDK `LinkedHashMap`, reason names it).
  - `duplicates`: two entries declaring `p.A` with priorities 0 and 1 → `Exact` from priority 0; same priority at `m/src/main/java/p/A.java` and `m/src/test/java/p/A.java` → the main one, `Likely`; same priority at `x/p/A.java` and `y/p/A.java` → `Err("2 declarations found")`.
  - `overloads`: `class A { void f(){} void f(int x){} }` + `"f"` → `Err("2 overloads")`.
  - `cyclic_extends_stops` (Review Focus 3): `class A extends B {}` and `class B extends A {}` + `"x"` → `Err`, returns promptly.
  - `generic_and_qualified_extends` (Review Focus 4): `package q; class Base<T> { int k; }` and `package r; class Sub extends q.Base<String> {}` → `Sub` + `"k"` resolves to `Base`'s line, `Exact`; `package r; import q.*; class Sub2 extends Base<String> {}` → `Exact` (one wildcard match).
  - `wildcard_ambiguity`: `import a.*; import b.*;` with `a.X` and `b.X` both indexed, `class S extends X { }`, `S` + `"m"` where both declare `m` → `Err` (a `Possible` link never reaches an anchor).
  - `top_level_class_uses_package`: a file at `weird/place/A.java` with `package p;` → `Some("p.A")`.

- [ ] **Step 2: Run** `cargo test -p code-index --test anchors` — FAIL.

- [ ] **Step 3: Implement** `build`, `resolve_type` and `code_anchor`. Type resolution order (spec §4): single-type import → same file / enclosing nesting → same package → wildcards (one match keeps the confidence, several give `Possible`) → a fully qualified name as written → unresolved. Walk `extends` with a visited set. `code_anchor` maps `Possible` to unresolved (`"ambiguous supertype <name>"`).

- [ ] **Step 4: Run** `cargo test -p code-index` — PASS; `cargo clippy -p code-index --all-targets -- -D warnings` — clean.

- [ ] **Step 5: Commit** `feat(code-index): resolver and code_anchor with confidence (DEF-001)`.

---

### Task 3: `definition` at a cursor

**Files:**
- Create: `crates/code-index/src/nav.rs`
- Modify: `crates/code-index/src/lib.rs`
- Test: `crates/code-index/tests/nav.rs`

**Interfaces:**
- Consumes: `Index`, `resolve_type`, `Confidence` (Task 2).
- Produces:
  ```rust
  #[derive(Serialize, Clone, PartialEq, Debug)]
  pub struct Target { pub path: String, pub line: u32, pub confidence: Confidence, pub label: String, pub class_name: String }
  impl Index {
      /// `line` 1-based, `col` 1-based UTF-16 (Monaco). `path` must be an indexed file; otherwise empty.
      pub fn definition(&self, path: &str, text: &str, line: u32, col: u32) -> Vec<Target>;
  }
  pub(crate) fn utf16_to_byte(line_text: &str, col: u32) -> Option<usize>;
  ```
  `label` is the symbol plus where it is, e.g. `"Repository.ownerId"`, `"PriceRuleRepository"`, `"local r"`.

- [ ] **Step 1: Write the failing tests** (`tests/nav.rs`, fixture index as in Task 2; find cursor positions by searching the fixture text for the token, never hard-coded columns):
  - `type_identifier`: cursor on `PriceRuleRepository` in `LeakLab.java`'s import line → one target, `PriceRuleRepository.java` declaration line, `Exact`.
  - `superclass_field_from_subclass`: cursor on `ownerId` in `return ownerId;` → `Repository.java` line 6, `Exact`.
  - `this_field`: cursor on `snapshot` in `this.snapshot = …` → its declaration, `Exact`.
  - `local_variable`: cursor on the `r` in `r.register();` → the `PriceRuleRepository r = …` line, `Exact`.
  - `receiver_method`: cursor on `register` in `r.register();` → `register`'s line, `Likely`.
  - `unknown_receiver_lists_candidates`: `class Z { void g(Object o) { o.run(); } }` added to the index, cursor on `run` → every indexed method named `run`, all `Possible`, at least the two in `Nesting.java`.
  - `jdk_type_empty`: cursor on `HashMap` in `new HashMap<>()` → empty.
  - `unicode_column` (Review Focus 2): text `class U { String s = "éé"; int k; int m = k; }` with the cursor on the last `k` → the `int k` line; `utf16_to_byte("é𝄞x", 4) == Some(6)`.
  - `non_identifier_empty` (Review Focus 5): cursor in whitespace, inside a `// comment`, and inside a string literal → empty.
  - `unknown_path_empty`: `definition("../../etc/passwd", "class A{}", 1, 7)` → empty.

- [ ] **Step 2: Run** `cargo test -p code-index --test nav` — FAIL.

- [ ] **Step 3: Implement** `definition`: re-parse `text`, find the smallest named node at the point, act only on `identifier` / `type_identifier` nodes, then apply the spec §4 cursor rules in order: local or parameter in the enclosing method → field via `this.` or bare name (enclosing types and their superclasses) → type name → `recv.name` with `recv`'s declared type read from a local, parameter or field (`Likely`) → all same-named declarations (`Possible`).

- [ ] **Step 4: Run** `cargo test -p code-index` — PASS; clippy clean.

- [ ] **Step 5: Commit** `feat(code-index): best-effort go-to-definition with confidence`.

---

### Task 4: `references`

**Files:**
- Modify: `crates/code-index/src/nav.rs`
- Test: `crates/code-index/tests/nav.rs`

**Interfaces:**
- Consumes: `definition`, `Target` (Task 3).
- Produces:
  ```rust
  impl Index {
      pub fn references(&self, path: &str, text: &str, line: u32, col: u32, read: &dyn Fn(&str) -> Option<String>) -> Vec<Target>;
  }
  pub const MAX_REFERENCES: usize = 1_000;
  ```
  Each `Target.label` is the referencing line's trimmed text, capped at 200 chars.

- [ ] **Step 1: Write the failing tests:**
  - `field_references_across_files`: cursor on `ownerId`'s declaration in `Repository.java` → hits include the `this.ownerId = ownerId;` line in `Repository.java` and `return ownerId;` in `PriceRuleRepository.java`, both `Exact`; `read` is a closure over the fixture files.
  - `type_references`: cursor on `class PriceRuleRepository` → hits include `LeakLab.java`'s import line and its use sites.
  - `only_matching_files_read`: a `read` closure that counts calls; for `ownerId` it is called only for files whose text contains `ownerId` (filter on Task 1's `idents`).
  - `unprovable_is_possible`: `class Z { void g(Object o) { o.run(); } }` → references of `Nesting`'s first `run` include the `o.run()` line as `Possible`.
  - `capped`: 1,200 generated files each containing one reference → exactly `MAX_REFERENCES` hits.
  - `read_failure_skips`: a `read` returning `None` for one file → no panic, that file's hits are absent.

- [ ] **Step 2: Run** — FAIL. **Step 3: Implement:** filter files by `idents` binary search, `read` only those, resolve each occurrence with Task 3's rules. **Step 4: Run** `cargo test -p code-index` — PASS; clippy clean.

- [ ] **Step 5: Commit** `feat(code-index): find-references with confidence`.

---

### Task 5: Feed the index from `sources.rs` and expose Tauri commands

**Files:**
- Modify: `apps/desktop/src-tauri/Cargo.toml` (append `code-index.workspace = true`)
- Modify: `apps/desktop/src-tauri/src/sources.rs` (`SourceIndex` gains `code: code_index::Index`; `build`, `read_for_class`, `class_of` use; tests)
- Modify: `apps/desktop/src-tauri/src/lib.rs` (three commands appended after existing ones; append to `generate_handler!`)

**Interfaces:**
- Consumes: `code_index::{build, Entry, Index, CodeAnchor, Unresolved, Target}` (Tasks 2–4).
- Produces (IPC, used by Tasks 6–7):
  - `read_source(class_name) -> Option<SourceFile>` where `SourceFile { path, text, anchor: CodeAnchor }` (new field; `None` still means "no file").
  - `code_anchor(class_name: String, member: Option<String>) -> AnchorResult`, with `#[derive(Serialize)] #[serde(rename_all = "snake_case")] enum AnchorResult { Anchor(CodeAnchor), Unresolved(String) }` in `lib.rs` (JSON `{"anchor":{…}}` or `{"unresolved":"…"}`).
  - `definition(path: String, line: u32, col: u32) -> Vec<Target>`
  - `references(path: String, line: u32, col: u32) -> Vec<Target>`
  - `SourceIndex` methods: `anchor(&self, class: &str, member: Option<&str>) -> Result<CodeAnchor, Unresolved>`, `definition(&self, path, line, col) -> Vec<Target>`, `references(&self, path, line, col) -> Vec<Target>`; the last two read `path`'s text only if it is an indexed file, else return empty.

- [ ] **Step 1: Write the failing tests** in `sources.rs`:
  - `read_for_class_uses_anchor`: build from `testing/fixtures/java` (path via `env!("CARGO_MANIFEST_DIR")`); `read_for_class("com.example.leaks.repo.PriceRuleRepository$1")` → path ends `PriceRuleRepository.java`, `anchor.confidence == Likely`.
  - `read_for_class_jdk_none`: `java.util.HashMap` → `None`.
  - `package_beats_path`: a temp root with `odd/Foo.java` containing `package com.acme;` → search for `"foo"` yields target `com.acme.Foo`.
  - `definition_rejects_unindexed_path`: `definition("../../etc/passwd", 1, 1)` → empty.
  - Existing tests still pass (`tree_lists_…`, `annotations_…`, `search_…`).
- [ ] **Step 2: Run** `cargo test -p heap-analyzer-ai` — FAIL.
- [ ] **Step 3: Implement.** `build` collects `Entry { source_id: 0, priority: 0, … }` for files ≤ 2 MB (read with `fs::read_to_string`, skip on error) and calls `code_index::build` inside the same blocking call `set_source_root` already uses. `read_for_class` = `anchor(class, None)` → read the anchor's file (size cap kept). `class_of` → `code.top_level_class(rel)`, falling back to today's path rule. Remove the `shortcut:` comment on `class_of` and the "Replaced by … Phase 2" doc line, since this is that change.
- [ ] **Step 4: Run** `cargo test -p heap-analyzer-ai` and `cargo clippy -p heap-analyzer-ai --all-targets -- -D warnings` — PASS, clean.
- [ ] **Step 5: Commit** `feat(desktop): source index uses code-index anchors; code_anchor/definition/references commands`.

---

### Task 6: Anchors in the Code view and peek

**Files:**
- Modify (append only): `apps/desktop/src/ipc/types.ts`, `apps/desktop/src/ipc/api.ts`, `apps/desktop/src/dev/mockIpc.ts`
- Modify: `apps/desktop/src/features/code/CodeView.tsx`, `EmptySource.tsx`, `PeekZone.tsx`
- Test: `apps/desktop/src/features/code/anchors.test.ts` (new), `apps/desktop/e2e/code-sync.spec.ts` (append)

**Interfaces:**
- Consumes: Task 5's IPC.
- Produces:
  ```ts
  export type Confidence = "exact" | "likely" | "possible";
  export interface CodeAnchor { path: string; line: number; confidence: Confidence; source: "repo"; class_name: string }
  export type AnchorResult = { anchor: CodeAnchor } | { unresolved: string };
  export interface NavTargetHit { path: string; line: number; confidence: Confidence; label: string; class_name: string }
  // SourceFile gains: anchor: CodeAnchor
  api.codeAnchor(className: string, member?: string): Promise<AnchorResult>
  api.definition(path: string, line: number, col: number): Promise<NavTargetHit[]>
  api.references(path: string, line: number, col: number): Promise<NavTargetHit[]>
  ```
  (`NavTargetHit`, not `Target`/`NavTarget`, because `NavTarget` already exists in `app/router`.)

- [ ] **Step 1: Write the failing tests.**
  - `anchors.test.ts` (vitest, against `mockIpc`): `codeAnchor` of a mock class with a superclass field returns the superclass's `class_name` and line; an unknown class returns `{ unresolved }`.
  - e2e appended to `code-sync.spec.ts`:
    - `"a class opened from search lands on its declaration line with its confidence"`: open the palette, pick a class hit, expect the path bar to contain the file path and the text `exact`, and the editor's cursor line to equal the mock anchor line.
    - `"an unresolved class says why, never shows a wrong file"`: select a JDK class; expect `No source for java.util.HashMap: no source for java.util.HashMap` (from `EmptySource`) and no editor.
    - `"peek field goes to its declaration (DEF-001)"`: open a peek on an object whose class inherits a field; click that field's name; expect the path bar to show the superclass file.
- [ ] **Step 2: Run** `cd apps/desktop && pnpm test && pnpm e2e` — the new ones FAIL.
- [ ] **Step 3: Implement.**
  - mock: `readSource` adds `anchor`; append `code_anchor`, `definition`, `references` cases with a small table that includes one superclass field and returns `{ unresolved: "no source for <name>" }` for `java.*`.
  - `CodeView`: when `sel.line` is null and no frame line, reveal `file.anchor.line`; the path bar shows `{file.path} · {file.anchor.confidence}`; when `readSource` gives `null`, call `api.codeAnchor(className)` and pass the reason to `EmptySource`.
  - `EmptySource`: optional `reason` prop, rendered as `No source for {className}: {reason}` through `visibleText`.
  - `PeekZone`: fetch the object's class with `api.objectSummary([id])`; each field name becomes a button that calls `codeAnchor(class_name, field)` and on `anchor` does `useSelection.getState().select({ file: anchor.class_name, line: anchor.line })`; on `unresolved`, show the reason inline.
- [ ] **Step 4: Run** `pnpm build && pnpm test && pnpm e2e` — PASS.
- [ ] **Step 5: Commit** `feat(code): open sources at their CodeAnchor; unresolved reasons; peek to field declaration`.

---

### Task 7: Go-to-definition and find-references in Monaco

**Files:**
- Create: `apps/desktop/src/features/code/NavResults.tsx`, `apps/desktop/src/features/code/navigation.ts`, `apps/desktop/src/features/code/navigation.test.ts`
- Modify: `apps/desktop/src/features/code/CodeView.tsx`
- Test: `apps/desktop/e2e/code-sync.spec.ts` (append)

**Interfaces:**
- Consumes: `api.definition`, `api.references`, `NavTargetHit` (Task 6).
- Produces:
  ```ts
  // navigation.ts
  export type NavOutcome = { jump: NavTargetHit } | { list: NavTargetHit[] } | { none: true };
  export function outcome(hits: NavTargetHit[]): NavOutcome; // exactly one hit and it is "exact" → jump; zero → none; else list
  export function registerNavigation(ed: monaco.editor.IStandaloneCodeEditor, path: () => string | null, show: (title: string, hits: NavTargetHit[]) => void): monaco.IDisposable;
  // NavResults.tsx
  export function NavResults(props: { title: string; hits: NavTargetHit[]; onClose: () => void }): JSX.Element;
  ```
  Rule: only a single `exact` result jumps without a list, so every non-exact result is shown with its label.

- [ ] **Step 1: Write the failing tests.**
  - `navigation.test.ts`: `outcome([])` → `{none}`; one exact → `{jump}`; one likely → `{list}`; two exact → `{list}`.
  - e2e appended:
    - `"F12 on a field use jumps to its superclass declaration"`: open the mock file that uses an inherited field, put the cursor on it, press `F12`, expect the path bar to show the superclass file.
    - `"go to definition with several candidates lists them with labels"`: cursor on an ambiguous method call, `F12`, expect a region `Definitions` listing rows that contain `possible`; Enter on a row opens it; `Escape` closes the list.
    - `"Shift+F12 lists references with confidence"`: expect a region `References` with rows that contain `exact`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.** `registerNavigation` registers a `DefinitionProvider` and a `ReferenceProvider` for `java` that act only when the request's model is `ed.getModel()`, and returns their disposables (dispose on unmount). Definition: `{jump}` in the same file → return a `Location` on the current model; `{jump}` elsewhere → `select({ file: hit.class_name, line: hit.line })` and return `[]`; `{list}` → `show("Definitions", hits)` and return `[]`. References always `show("References", hits)` and return `[]`, because Monaco's peek cannot show confidence labels or files without models. Set the `Editor`'s `path` prop to `file.path` so models are per file. `NavResults`: a `<section aria-label={title}>` under the editor, like `PeekZone`; each row is a button `{label} — {path}:{line} · {confidence}`, text through `visibleText`; click or Enter selects; Escape closes and refocuses the editor. Extend the mock `definition`/`references` so the e2e cases have data.
- [ ] **Step 4: Run** `pnpm build && pnpm test && pnpm e2e` — PASS.
- [ ] **Step 5: Commit** `feat(code): labelled go-to-definition and find-references in Monaco`.

---

### Task 8: Gates and PR

- [ ] **Step 1:** Run every gate and keep the output:
  `cargo fmt --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `cargo test --workspace` · `cargo deny check` · `cd apps/desktop && pnpm build && pnpm test && pnpm e2e` · `bash .github/scripts/hygiene.sh`. Expected: all pass, `hygiene ok`.
- [ ] **Step 2:** Rebase onto `origin/main` (sync tool in a worktree), re-run the gates.
- [ ] **Step 3:** Push `claude/feat-i-code-intel-f763e5`; open a PR to `main` titled `feat: code intelligence (tree-sitter index, resolver, CodeAnchors, navigation)`. The body lists FR-CODE-01/02/04, the DEF-001 test, the contract additions (`class_name` on `CodeAnchor` and `Target`, `reason` on unresolved), and the gate results, ending with the Claude Code attribution line.
