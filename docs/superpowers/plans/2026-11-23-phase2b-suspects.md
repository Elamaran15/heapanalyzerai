# Phase 2b Suspects and Confidence Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Rule-free object and class-group suspects, merged into the rules' findings, plus an engine-owned confidence on every finding, shown everywhere findings go.

**Architecture:** A new `suspect` detector in `crates/heap-core/src/detect/suspects.rs` runs with the 8 rules; a merge step at the end of `detect::run_with` folds suspects into matching rule findings and sets confidence. `Finding` gains `confidence` + `confidence_why`, `Citation` gains `Route`. Consumers (export, AI compact format, MCP, UI) render the new fields.

**Tech Stack:** Rust 2024 (heap-core, report, ai-core, heapai), React/TS + vitest + Playwright (apps/desktop).

**Spec:** `docs/superpowers/specs/2026-11-23-phase2b-suspects-design.md`

## Global Constraints

- Own engine; never open or port anything under `tools/`, `testing/fixes/`, `testing/work/`.
- Every read bounds-checked; malformed input returns `HeapError`/`Stop::Failed`, never panics.
- Titles carry class/field names and sizes only, never String values or thread names.
- Heap text in the UI goes through `visibleText`; in the AI format it is labelled untrusted (`*_untrusted` keys).
- No new dependencies.
- Thresholds: suspect ≥ 10 % of reachable bytes; chain step ≥ 80 % of the parent; ≤ 5 object suspects; ≤ 3 class-group suspects; ≤ 10 000 children scanned; ≤ 50 sampled paths; 10 s shared path deadline; 64-hop dominator ancestor test. All `const` in `suspects.rs`.
- `DETECTOR_VERSION` = 2; `PLAYBOOK_VERSION` = `"oom-2"`.
- Confidence reasons, exact copy:
  - Low (no retention): "Retained sizes weren't available, so sizes are estimates."
  - High (merged): "A known pattern and the memory layout point at the same place."
  - High (engine-waste): "Counted directly from every object."
  - Medium (rule alone): "Matches a known pattern; the memory layout doesn't single it out."
  - Medium (suspect alone): "The memory layout points here; no known pattern explains it yet."
  - Sampled suffix: " Based on a sample." and one step lower, never below Low.
- Commit trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. A class loader or class mirror that dominates nearly everything: rules must not all merge into it and turn High (ancestor test uses only the accumulation point). Test in Task 4.
2. Suspect chain ends in a collection whose elements are collection internals only (`HashMap$Node` with null values): "what piles up" may be empty; the finding must still be built without a Class citation and without panicking. Test in Task 2.
3. Retention unavailable (`reachable` is Err): suspect detector returns no findings (status Ok or Failed, never panics) and every rule finding is Low. Test in Task 1 and Task 2.
4. Two candidates producing the same suspect id: both kept as `#2`. Test in Task 2.
5. Heap class names containing markup (`<img…>`) in a Route render as text in the UI. Test in Task 7.

---

### Task 1: Confidence and Route types through the engine and all constructors

**Files:**
- Modify: `crates/heap-core/src/detect/mod.rs` (types, `DETECTOR_VERSION`, Low when retention unavailable in `run_with`)
- Modify: `crates/heap-core/src/detect/rules.rs` (`finding()` default; engine-waste High; per-key-duplication sampled)
- Modify every `Finding { … }` literal: `crates/heap-core/src/detect/tests.rs:32`, `crates/heap-core/src/verify.rs:196`, `crates/ai-core/src/pack.rs:518`, `crates/heapai/src/mcp.rs:735`, `crates/report/src/tests.rs:38`
- Add a `Citation::Route` arm wherever a `match` on `Citation` is exhaustive (the compiler lists them); in `crates/report/src/lib.rs` write Task 6's real line now, elsewhere a no-op arm
- Test: `crates/heap-core/src/detect/tests.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
  #[serde(rename_all = "lowercase")]
  pub enum Confidence { High, Medium, Low }
  impl Confidence { pub fn lower(self) -> Confidence }   // High→Medium→Low→Low
  // Finding gains: pub confidence: Confidence, pub confidence_why: String
  // Citation gains: Route { hops: Vec<RouteHop>, matched: u64, sampled: u64 }
  #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
  pub struct RouteHop { pub class_name: String, pub field: Option<String>, pub root_kind: Option<String> }
  pub(crate) const WHY_LOW, WHY_HIGH_MERGED, WHY_HIGH_COUNTED, WHY_RULE, WHY_SUSPECT, SAMPLED: &str  // copy from Global Constraints
  pub(crate) fn sampled(f: &mut Finding)   // lower() + append SAMPLED
  ```
  Re-export `Confidence`, `RouteHop` from `heap_core` like `Citation`.

- [ ] **Step 1: Write the failing tests** in `detect/tests.rs`:
  `rule_findings_are_medium` — `static_map_dump().open().findings()`, the `static-collection` finding has `Confidence::Medium` and `confidence_why == WHY_RULE`.
  `waste_findings_are_high` — a dump with ≥ 1 % duplicate strings (reuse an existing waste test dump) → `engine-waste` finding `Confidence::High`, `WHY_HIGH_COUNTED`.
  `no_retention_means_low` — `run_with(&d, &[("fine", dummy)], BUDGET, Err("x".into()))` → finding `Confidence::Low`, `WHY_LOW`.
  `lower_never_goes_below_low` — `Low.lower() == Low`, `High.lower() == Medium`.
- [ ] **Step 2:** `cargo test -p heap-core detect::` → FAIL to compile (no `Confidence`).
- [ ] **Step 3:** Implement. `finding()` sets Medium/WHY_RULE; `engine_waste` overrides to High/WHY_HIGH_COUNTED; `per_key_duplication` calls `sampled()` when it hit `DUP_SAMPLE`; `run_with` sets every finding Low/WHY_LOW when `reachable` is Err (before sorting). Bump `DETECTOR_VERSION` to 2. Fix all other literals (`Confidence::Medium`, `WHY_RULE.into()`).
- [ ] **Step 4:** `cargo test --workspace` → PASS.
- [ ] **Step 5: Commit** `feat(engine): confidence on every finding`.

### Task 2: Object suspects (accumulation point)

**Files:**
- Create: `crates/heap-core/src/detect/suspects.rs`
- Modify: `crates/heap-core/src/detect/mod.rs` (`mod suspects;`), `rules.rs` (`ALL` gains `("suspect", suspects::suspects)` last; `is_collection`, `simple_name`, `human`, `object`, `finding` become `pub(super)`)
- Modify: `crates/heap-core/src/detect/fixes.rs` (`pub const ACCUMULATION: FixGuidance`)
- Modify: `crates/heap-core/src/retention/mod.rs` (`holder_field`)
- Test: `crates/heap-core/src/detect/tests.rs`

**Interfaces:**
- Consumes: `HeapDump::dominator_children(Some(id), 0, n)`, `immediate_dominator`, Task 1 types.
- Produces:
  ```rust
  // retention/mod.rs
  /// The field (or array slot as "[i]") of `parent` that points straight at `child`; None if it doesn't.
  pub fn holder_field(&self, parent: u64, child: u64) -> Result<Option<String>>
  // suspects.rs
  pub(super) fn suspects(ctx: &Ctx) -> Result<Vec<Finding>, Stop>
  /// For the merge (Task 4): what a suspect stands for. Stored beside the finding, not serialised.
  pub(crate) struct SuspectKeys { pub chain: Vec<u64>, pub accumulation: u64, pub piled_class: Option<String>, pub class: Option<String>, pub field: Option<(String, String)> }
  ```
  The detector fn signature is fixed (`fn(&Ctx) -> Result<Vec<Finding>, Stop>`), so `SuspectKeys` are recomputed in Task 4 from the finding's own evidence: chain = all `Citation::Object` ids of the suspect, accumulation = the second Object citation, piled/class = `Citation::Class`, field = `Citation::Field`. Order the evidence accordingly: Object(candidate), Object(accumulation), Field?, Class?, Count("children"), Route, then Object(each intermediate chain node) last.

Algorithm (spec §4.1): candidates = root children with retained ≥ 10 % (≤ 5); walk largest child while ≥ 80 %, stopping at an `is_collection` class; elements = dominator BFS from the accumulation point skipping internals (class names ending in `[]` of `java.lang.Object`, or containing `$Node`, `$Entry`, `$TreeNode`), ≤ 10 000 visited (else `sampled`); group elements by class, top class becomes the Class citation. Skip when the accumulation point's class is `java.lang.ref.Finalizer`, `java.lang.ref.ReferenceQueue`, or the holder field is `classes` on a `*ClassLoader`. Route = `retention_paths(candidate, 1)` first path, hops without ids. Id per spec (`#2`… on repeats). Confidence Medium/WHY_SUSPECT.

- [ ] **Step 1: Write the failing tests:**
  `object_suspect_names_the_holder_field` — dump: root thread-less sticky class `com/a/Cache` with instance field holder: `Cache.entries` → `java/util/HashMap` → table `Object[]` → 3 000 `com/a/Session` instances each with a 4 KiB `byte[]`. Assert one `suspect` finding, id `suspect:java.util.HashMap:com.a.Cache.entries`, title_plain contains `"entries"` and `"Session"`, evidence has a `Class{class_name:"com.a.Session", instances:3000,..}` and a `Route`.
  `suspect_on_internal_only_collection_has_no_class` — the same map whose table holds only `HashMap$Node` with null values but a big array elsewhere under it; finding built, no `Citation::Class`.
  `no_retention_no_suspects` — `run_with(&d, &[("suspect", suspects)], BUDGET, Err(..))` → status not panic, zero suspect findings.
  `repeated_suspect_ids_get_a_number` — two separate `Cache` instances (two roots) each ≥ 10 % → ids `…entries` and `…entries#2`.
  `finalizer_is_not_a_suspect` — a big chain under `java/lang/ref/Finalizer` → no suspect.
  `holder_field_finds_direct_field` (retention tests) — `holder_field(cache, map) == Some("entries")`, `holder_field(cache, table) == None`.
- [ ] **Step 2:** `cargo test -p heap-core suspect` → FAIL.
- [ ] **Step 3:** Implement `holder_field` (reuse `paths::edge_slot` + `slot_name`), `fixes::ACCUMULATION` (summary "Something keeps adding to this and nothing removes from it"; steps: find who adds to the field, what should remove, bound it or give entries a lifetime; before/after a short Java snippet with an unbounded map vs a bounded one), then `suspects`.
- [ ] **Step 4:** `cargo test -p heap-core` → PASS.
- [ ] **Step 5: Commit** `feat(engine): object suspects at the accumulation point`.

### Task 3: Class-group suspects with grouped routes

**Files:** Modify `crates/heap-core/src/detect/suspects.rs`; Test `detect/tests.rs`.

**Interfaces:** Produces findings id `suspect-class:{class}`; evidence Class, Count("instances"), up to 3 Route, Object(one sample).

Algorithm (spec §4.2): after object suspects, `class_retained()` rows ≥ 10 % with no instance ≥ 10 %; skip `java.lang.String`, `byte[]`, `char[]`, `java.lang.Object[]`, boxed primitives, and any class that is an object suspect's piled-up class; ≤ 3. Sample ≤ 50 instances largest retained first (needs a pass over the index for that class's ids; use `retained_sizes`), `retention_paths(id,1)` each, stop early at a 10 s `Instant` deadline; drop the last hop, group by `Vec<RouteHop>`, top 3 by count → `Route{matched, sampled}`. Any `truncated` path or early stop → `sampled()`.

- [ ] **Step 1: Failing tests:**
  `class_group_suspect_groups_routes` — fixture requirements (build it with `DumpBuilder`): 200 `com/a/Session` objects, each retaining a 4 KiB `byte[]`, together ≥ 10 % of reachable; no single object dominates more than a handful of them (each Session reachable along two independent paths, e.g. from a static `Registry.byUser` array for 150 / `Other.list` for 50, and from per-Session root objects); the shortest path for the 150 runs through `Registry.byUser`, for the 50 through `Other.list`. Assert finding `suspect-class:com.a.Session`, `Route`s with `sampled == 50`, sorted by `matched` desc, the top route's hops naming `com.a.Registry` and field `byUser`.
  `class_group_skips_object_suspects_class` — Task 2's Cache fixture → no `suspect-class:com.a.Session`.
  `strings_are_not_class_group_suspects` — many `java/lang/String` with no owner → none.
- [ ] **Step 2:** `cargo test -p heap-core class_group` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test -p heap-core` → PASS.
- [ ] **Step 5: Commit** `feat(engine): class-group suspects with grouped GC-root routes`.

### Task 4: Merge suspects into rule findings

**Files:** Modify `crates/heap-core/src/detect/mod.rs` (`fn merge(d: &HeapDump, findings: Vec<Finding>, retention: bool) -> Vec<Finding>`, called in `run_with` before sorting and before the Low override); Test `detect/tests.rs`.

**Interfaces:** Consumes Task 2's evidence order. Match rules (spec §4.4): rule Object ∈ suspect's Object ids; or rule Object's `immediate_dominator` chain hits the accumulation point within 64 hops; rule Class == suspect Class; rule Field (class, field) == suspect Field ignoring `is_static`. Merge into the most severe, then largest, matching rule finding: append suspect citations not already present (compare with a `PartialEq` on `Citation` — derive it), severity = min (more severe), `retained_bytes` = max, confidence High/WHY_HIGH_MERGED unless the rule was sampled (then `sampled()` after). Suspect dropped. Suspects never merge with suspects.

- [ ] **Step 1: Failing tests:**
  `static_collection_and_suspect_merge` — `static_map_dump()` grown so the byte[] ≥ 10 %: one finding only, detector `static-collection`, `Confidence::High`, evidence contains a `Route`.
  `rule_below_accumulation_merges` — rule citing a `Session`'s `byte[]` under the Task 2 cache (use a dummy detector that cites that id) merges, High.
  `class_loader_does_not_swallow_rules` — a class mirror dominating everything with the accumulation point deep inside one branch, plus a dummy rule citing an object in a different branch → rule stays Medium, suspect stays separate.
  `unmatched_suspect_stays` — suspect with no rule → Medium, detector `suspect`.
- [ ] **Step 2:** `cargo test -p heap-core merge` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test --workspace` → PASS.
- [ ] **Step 5: Commit** `feat(engine): one finding per culprit, High when a rule and a suspect agree`.

### Task 5: Under-filled collections

**Files:** Modify `crates/heap-core/src/detect/rules.rs` (`engine_waste`), `fixes.rs` (`UNDERFILLED`); Test `detect/tests.rs`.

Rule (spec §4.6): ArrayList `size > 0 && size*2 < elementData.length`; HashMap/LinkedHashMap `size > 0 && size*4 < table.length`; wasted = unused slots × `id_size`. Finding `engine-waste:underfilled-collections`, title_plain `"{n} collections are mostly empty space, wasting {bytes}"`, Count("under-filled collections"), Object(example); same `worth`/`sev`; High/WHY_HIGH_COUNTED.

- [ ] **Step 1: Failing tests:** `underfilled_lists_and_maps_are_waste` (400 ArrayLists size 1 cap 1 000 → finding, wasted = 400×999×8); `full_collections_are_not_waste` (size 8 cap 10 → none); `empty_collections_stay_separate` (size 0 → only `empty-collections`).
- [ ] **Step 2:** `cargo test -p heap-core underfilled` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test -p heap-core` → PASS.
- [ ] **Step 5: Commit** `feat(engine): flag mostly empty collections`.

### Task 6: Export, AI format, playbook, MCP

**Files:** Modify `crates/report/src/lib.rs` (Confidence column next to Severity; reason line under each finding; `citation()` Route arm `"{matched} of {sampled}: A → B.field → C"`), `crates/ai-core/src/compact.rs` (finding row gains `confidence`; new `routes` table with `class_untrusted`), `crates/ai-core/src/playbook.rs` (`PLAYBOOK_VERSION = "oom-2"`), `crates/ai-core/playbook/oom.md` (one line: "Each finding has an engine confidence. Never present a Low finding as certain; prefer High findings when choosing what to explain first."), `crates/ai-core/playbook/examples.json` (add `"confidence"` to the findings). MCP passes through serde; only update its test literal (done in Task 1) and any snapshot.

- [ ] **Step 1: Failing tests:** report `export_shows_confidence` (markdown contains `"Confidence"` header and `"High"`); report `route_citation_reads_as_a_line`; compact `compact_carries_confidence_and_routes` (output contains `confidence` and `class_untrusted` in a routes table); playbook test asserts version `oom-2`.
- [ ] **Step 2:** `cargo test -p report -p ai-core` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test --workspace` → PASS.
- [ ] **Step 5: Commit** `feat: confidence and routes in the export and AI format`.

### Task 7: UI

**Files:** Modify `apps/desktop/src/ipc/types.ts` (`Confidence = "high"|"medium"|"low"`, Finding fields, Citation `route` with `RouteHop`), `src/features/findings/FindingsView.tsx` (row shows `Confidence: High` text), `FindingDetail.tsx` (header line `Confidence: High` + `confidence_why` beneath; `Evidence` case `"route"` renders `"{matched} of {sampled}: "` + hops joined `" → "`, each hop `class` or `class.field` via `visibleText`), `src/dev/mockIpc.ts` (one merged `static-collection` High with a Route, one `suspect` Medium, one waste High, every finding gets confidence; one route class name `"<img src=x>Evil"` to prove escaping); Tests `FindingsView.test.tsx`, `e2e/findings.spec.ts`.

- [ ] **Step 1: Failing tests:** vitest `shows confidence as text` (row has `Confidence: High`); vitest `route evidence renders as one escaped line` (contains `"of"` and `"→"`, no `img` element in the DOM); e2e in `findings.spec.ts`: open the suspect finding, see `Confidence: Medium` and its reason, axe clean.
- [ ] **Step 2:** `pnpm.cmd vitest run src/features/findings` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `pnpm.cmd build; pnpm.cmd vitest run; pnpm.cmd exec playwright test` (from `apps/desktop`, not in parallel with cargo) → all PASS.
- [ ] **Step 5: Commit** `feat(ui): confidence and GC-root routes on findings`.
