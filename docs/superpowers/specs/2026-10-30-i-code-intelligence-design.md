# Sub-project I: code intelligence: design

**Status:** for founder review. **Date:** 2026-10-30. **Authority:** [MVP roadmap](2026-10-30-mvp-completion-roadmap-design.md) §4–5, [04 PRD](../../04-PRD.md) §6.4 FR-CODE-01/02/04, [CLAUDE.md](../../../CLAUDE.md).

## 1. Goal

- **FR-CODE-01:** tree-sitter Java index plus our own resolver for `extends`, imports, nested (`Outer$Inner`), anonymous (`Outer$1`) and local classes, and superclass fields (DEF-001).
- **FR-CODE-02:** every heap class, field and frame gets a `CodeAnchor` with a confidence and `source: "repo"`, or is marked unresolved with a reason. Never a guessed location.
- **FR-CODE-04:** best-effort go-to-definition and find-references in Monaco, with confidence labels.

The Code view and peek use anchors instead of today's suffix match in `sources.rs`.

**Founder decisions (brainstorm):**
1. When navigation cannot pin one target, show every same-named candidate labelled `possible`. Heap anchors never use `possible`.
2. Duplicate fully-qualified names: highest source priority wins (`exact`); within one priority prefer `src/main` over `src/test` (`likely`); a remaining tie is unresolved ("2 declarations found").
3. Approach: an in-memory declarations-only index, built in the background; the fastest option that stays accurate.

## 2. Confidence

| Label | Meaning | Used by |
|---|---|---|
| `exact` | One declaration, found by its fully-qualified name, every hop certain | anchors, navigation |
| `likely` | Picked by a stated rule: duplicate tie-break, javac `$N` numbering, receiver type read from a local/field/parameter declaration | anchors, navigation |
| `possible` | One of several same-named candidates | navigation only |
| unresolved | No declaration, or a tie; always carries a reason | anchors |

A chain (superclass walk, nested lookup) takes its **weakest** link.

## 3. Crate `crates/code-index`

**Dependencies:** `tree-sitter` 0.27.x and `tree-sitter-java` 0.23.x (both MIT; checked with `cargo deny` before use), plus the workspace `rayon` for parallel parsing. Rust 2024, workspace deps.

**No I/O.** The crate never touches the filesystem or network. Callers hand it text:

```rust
pub struct Entry { pub source_id: u32, pub priority: u32, pub rel_path: String, pub text: String }
pub fn build(entries: Vec<Entry>) -> Index;          // parses in parallel, drops the trees
```

This is how sub-project H plugs in: a folder (today, in `sources.rs`), a git checkout or a zip each produce `Entry`s. The index does not care where they came from. Lower `priority` number = higher priority.

**What it keeps per file:** package, single-type imports, `.*` imports, and its types. **Per type:** binary name (`com.acme.Outer$Inner`, `Outer$1`, `Outer$1Local`), kind (class, interface, enum, record, annotation, anonymous, local), declaration line, the raw `extends` name, fields (name, line), methods (name, line, parameter count). Syntax trees are dropped after parsing, so memory stays at roughly 100–200 bytes per declaration.

**Public API:**

```rust
pub enum Confidence { Exact, Likely, Possible }
pub struct CodeAnchor { pub path: String, pub line: u32, pub confidence: Confidence, pub source: &'static str /* "repo" */ }
pub struct Unresolved { pub reason: String }          // e.g. "no source for java.util.HashMap", "2 declarations found"
pub struct Target { pub path: String, pub line: u32, pub confidence: Confidence, pub label: String }

impl Index {
    pub fn code_anchor(&self, class: &str, member: Option<&str>) -> Result<CodeAnchor, Unresolved>;
    pub fn definition(&self, path: &str, text: &str, line: u32, col: u32) -> Vec<Target>;
    pub fn references(&self, path: &str, text: &str, line: u32, col: u32, read: &dyn Fn(&str) -> Option<String>) -> Vec<Target>;
    pub fn files(&self) -> impl Iterator<Item = &str>;
}
```

`definition` and `references` take the open file's text, so the index never stores it. `references` gets a reader callback so the caller (who owns file access) supplies the text of candidate files.

**Limits and errors:** files over 2 MB are skipped (as today). A parse with errors keeps the declarations tree-sitter did recover. Nothing panics on malformed input; every lookup is an `Option`/`Result`. `references` stops at 1,000 hits.

## 4. Resolver (ours, heuristic, per 05 03-4)

**Binary names.** Nested member types: `Outer$Inner`. Anonymous classes: `$1`, `$2`, … numbered per top-level class in textual order (javac's order for the common case); labelled `likely`. Local classes: `Outer$1Local`; labelled `likely`. Checked against the fixtures' compiled `.class` files.

**Type-name resolution** inside a file, in order:
1. a single-type import;
2. a type declared in the same file, or nested in an enclosing type;
3. the same package;
4. `.*` imports: one match is `exact`, several are `possible`;
5. otherwise unresolved: `java.*`, `javax.*` and other JDK types give "no source for <name>".

**`code_anchor(class, member)`:**
- `class` is the heap's binary name. Find its declarations; apply the duplicate rule (§1 decision 2).
- `member = None`: the type's declaration line.
- `member = Some(name)`: a field with that name on the type, else on its superclass, walking `extends` through the index (DEF-001); then a method with that name. A member that is not found is unresolved. It never falls back to the class line.
- **Frames:** the Code view anchors the frame's class, opens that file, and uses the frame's own line number from the dump (already exact). The anchor's confidence is the class's.

**Go-to-definition at the cursor** (tree-sitter on the open file's text):
- a type identifier: type resolution above;
- `this.x` or a bare `x` that is not a local or parameter: a field of the enclosing type and its superclasses;
- a local or parameter: its declaration in the same method, `exact`;
- `recv.name(...)` or `recv.name` where `recv`'s declared type can be read from a local, parameter or field in the file: that type's member (with the superclass walk), `likely`;
- anything else: every declaration named `name` in the index, `possible`.

**Find-references:** filter indexed files by the identifier's text (word match), parse only those files, and keep each occurrence that resolves (by the same rules) to the target. Occurrences that could be the target but cannot be proven are kept as `possible`.

## 5. App wiring

**`sources.rs` (minimal change).** It keeps the folder walk, skip list, symlink refusal, size cap and file reading. `SourceIndex::build` also builds the `code_index::Index` from the files it found, on the blocking pool `set_source_root` already uses. `read_for_class` becomes anchor-based: it returns the file plus the anchor (or the `Unresolved` reason) instead of the suffix match. `class_of` uses the parsed package declaration instead of the path. Explorer tree and annotations keep their current behaviour.

**IPC (appended only):**
- `code_anchor(class_name, member?) -> {anchor} | {unresolved: reason}`
- `definition(path, line, col) -> Target[]`
- `references(path, line, col) -> Target[]`

These are appended to `generate_handler!`, `ipc/api.ts`, `ipc/types.ts` and `dev/mockIpc.ts`. `read_source`'s result gains `anchor?` and `unresolved?`; existing fields stay.

**Code view (`features/code`):**
- Opens at the anchor line when a class or field is selected; frames keep their own line.
- The path bar shows the confidence label as text (not colour only).
- Unresolved shows `EmptySource` with "No source for <class>: <reason>". Never a wrong file.
- Peek uses the anchor of the selected object's class.

**Monaco:** a `DefinitionProvider` and a `ReferenceProvider` registered for `java`, calling the new commands. Cross-file targets open in the Code view through the existing selection state. Each result's label (`exact` / `likely` / `possible`) appears in the peek list. All source-derived text goes through `escapeMarkdown`; nothing is rendered as HTML.

## 6. Security

- Source text is untrusted: parsed only, never executed, never rendered as HTML.
- No new file access paths: the crate has no I/O; `sources.rs` keeps the root confinement and symlink refusal; `definition`/`references` only accept paths that are in the index.
- No network, no port.

## 7. Testing

**Rust (`crates/code-index`), corpus `testing/fixtures/java`:**
- Every `.class` under `classes/` (javac's ground truth for binary names) anchors to the right file and declaration line.
- `PriceRuleRepository` + `ownerId` anchors to the declaration line in `Repository.java` (DEF-001).
- `LeakLab$1` and `PriceRuleRepository$1` anchor to the right `new … {` line.
- Unresolved cases: `java.util.HashMap`, a missing member, a duplicate tie.
- Duplicate rule: priority, `src/main` over `src/test`, tie.
- Wildcard imports: one match `exact`, two `possible`.
- Malformed Java returns partial declarations without panicking.
- Go-to-definition and find-references on the fixtures for a type, a field, a local and a method call.

**New fixture:** a small file with named nested, static nested, local and two anonymous classes (including one inside a nested class). It is compiled once with `javac` and its `.class` files committed beside the existing ones, so the numbering test has ground truth.

**App:** `sources.rs` tests updated for anchor-based reads. Vitest for the Monaco providers against mock IPC. One e2e test: open a frame, go to a definition, see the label.

**Gates:** fmt, clippy `-D warnings`, `cargo test --workspace`, `cargo deny check`, `pnpm build`, vitest, e2e, hygiene script.

## 8. Contract

The roadmap §5 contract `code_anchor(class, member?) -> CodeAnchor {path, line, confidence, source} | unresolved` is kept as written. Refinements: `confidence` is `exact | likely` for anchors; `unresolved` carries a `reason`. These are additions, so no roadmap change is needed.

**Note for H:** the index takes `Entry {source_id, priority, rel_path, text}`. A git or zip provider produces these (or extracts to a folder that `sources.rs` walks); source priority feeds the duplicate rule.

## 9. Out of scope

- Kotlin and Scala.
- Source jars and decompiled sources (GA).
- Overload resolution by argument types. A method anchor with several overloads of that name is unresolved ("N overloads"); navigation lists them as `possible`.
- Polymorphic call targets and call graph (FR-CODE-13, GA).
- A persistent on-disk index; it is rebuilt when a source root is set.
