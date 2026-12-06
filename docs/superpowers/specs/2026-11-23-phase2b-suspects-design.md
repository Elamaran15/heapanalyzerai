# Phase 2b — suspects no rule covers, and engine-owned confidence

Status: draft for approval · 2026-11-23 · builds on phase 2a (#43) and the AI playbook (#42)

## 1. Intent

Today every finding comes from one of 8 fixed rules (`crates/heap-core/src/detect/rules.rs`). When the real cause
is a shape no rule knows (a cache inside an ordinary object, a queue that never drains, a million small objects
of one class), the user gets no finding; the story only says "the biggest holder is X". Phase 2b adds
rule-free **suspects** found from the memory layout itself, merges them with the rules' findings, and gives every
finding a **confidence** the engine sets — the slot the AI playbook design (§3) reserved when it removed the AI's
own 0–1 score.

Why it matters: the playbook only works if the engine's finding list is the one complete list. The AI, the
export, the story and the Findings view must all see the same suspects with the same confidence.

## 2. Goals, non-goals, anti-goals

Goals
- **Object suspects:** one object that keeps a large share alive, plus the place inside it where memory piles up
  (the accumulation point) and what piles up there.
- **Class-group suspects:** many instances of one class that together keep a large share alive with no single
  owner, plus the routes from GC roots that hold most of them (grouped paths).
- **Under-filled collections:** collections whose backing array is mostly unused, as part of the waste rule.
- **One finding per culprit:** a suspect on the same object or class as a rule's finding is folded into that
  finding, never shown twice.
- **Confidence on every finding** (High / Medium / Low) with a one-line reason, computed by the engine.
- Everything flows through the existing `FindingReport`: Findings view, story, export, AI compact format, MCP.

Non-goals
- No change to the parser, the dominator build or the size model.
- No new view or tab; suspects are findings.
- The story keeps its current wording (it already names the largest finding).
- MAT comparison is phase 3.
- Thread-attributed memory and who-blocks-whom are phase 2c.

Anti-goals (a failure even if it works)
- A "High" that a rule and the layout don't both support.
- Two cards for the same culprit.
- Suspects that only restate JDK plumbing (the finalizer queue, a class loader's class table) as "your problem".
- Opening a 2.8 GB dump becoming noticeably slower: the suspects pass must stay within the existing 30 s
  per-detector budget and should take a few seconds.
- Heap text (class names, field names) rendered as HTML or passed to the AI unlabelled.

## 3. Approaches (decided)

1. **Analysis-time detector (chosen).** A new `suspects` detector runs with the rules; a merge step after all
   detectors folds overlaps; confidence is a field on `Finding`. Costs a few seconds on open; every consumer sees
   one list.
2. On-demand suspects when a finding or the Memory view opens. Faster open, but the export and the AI would not see
   suspects unless they asked separately, so lists could disagree — what the playbook exists to prevent.

The user chose 1, and ruled: **one finding with both** — the rule's explanation and fix, the suspect's numbers in
its evidence. A suspect with no matching rule is its own finding.

## 4. Design

### 4.1 Object suspects (accumulation point)

Algorithm from the published description of dominator-based leak suspects (own implementation; MAT is only run as
an oracle in phase 3):

1. **Candidates:** the virtual root's dominator children (thread objects, class mirrors, other GC roots' targets)
   whose retained size is at least **10 % of reachable bytes**; at most **5**, largest first. A class loader or
   class mirror that holds everything is fine as a candidate: step 2 walks down into it.
2. **Accumulation point:** from a candidate, follow its largest dominator child while that child retains
   **≥ 80 %** of the current node's retained size. Stop at the first node where no child does. That node is the
   accumulation point (it may be the candidate itself, or a leaf such as one huge `byte[]`).
   **Stop at collections** *(my call, from the builder check)*: when the walk reaches an object whose class passes
   the existing `is_collection` test, it stops there, so the accumulation point is the `HashMap`, not its
   `HashMap$Node[]`. "What piles up" then looks through the collection's backing array (`table`/`elementData`,
   and `HashMap$Node.value`/`key`) to the element objects. Every object the walk passed through is kept as the
   suspect's **chain** for merging (§4.4).
   **Holder field:** the field of the accumulation point's dominator parent that points straight at it, found
   from the parent's outgoing references (static field when the parent is a class mirror). If the parent does not
   reference it directly, there is no Field citation.
3. **What piles up:** among the accumulation point's dominator children, group by class: count and retained bytes
   per class, top 3. Scan at most **10 000** children (largest first, as `dominator_children` returns them); if the
   node has more, the counts are marked sampled.
4. **Skip as JDK plumbing:** a candidate whose accumulation point is `java.lang.ref.Finalizer` or its queue, or
   a class loader's `classes` table. These stay visible in the Memory view, just not as suspects.

Finding (detector `"suspect"`):
- id `suspect:{accumulation-point class}:{holder class}.{holder field}`, or `suspect:{accumulation-point
  class}:{parent class}` when there is no holder field (names, not object ids, like the other rules). A repeated id
  within one run gets `#2`, `#3`… in largest-first order, so `run_with`'s duplicate filter never drops a suspect.
- severity `ctx.severity(retained of the candidate)`.
- title_plain e.g. "`ReportCache` keeps 1.1 GB alive; it piles up in `entries` (1.2M `Session` objects)".
- title_expert names the full classes, the field and the counts.
- evidence: Object(candidate), Object(accumulation point), Field(holder class, field name, not static) when the
  accumulation point is reached through a field, Class(top piled-up class, count, retained), Count("children",
  n), and a Route (§4.3) from a GC root to the candidate.
- fix: a new generic `fixes::ACCUMULATION` — find what adds to the field, what should remove from it, bound it or
  give entries a lifetime.

### 4.2 Class-group suspects

From `class_retained()` (instances not dominated by their own class): a class whose retained bytes are ≥ 10 %
of reachable while **no single instance** reaches 10 %. Object suspects run first; a class that is already an
object suspect's top piled-up class is skipped *(my call: one culprit, one card)*. At most **3**, largest first; skip `java.lang.String`,
`byte[]`, `char[]`, `Object[]`, and boxed primitives on their own (their holders are what matter; they show up as
"what piles up" in object suspects or in the routes below).

**Grouped paths:** take up to **50** instances, largest retained first; for each, the shortest strong GC-root path
(`retention_paths(id, 1)`). Drop the instance hop and group the paths by their remaining sequence of
(class name, field). Report the top 3 groups as Routes with "n of 50 sampled". Share a **10 s** deadline across the
50 path searches, checked between calls (each call also has its own 200 ms `PATH_BUDGET`). A search that
returns `truncated`, or the shared deadline stopping the loop early, lowers confidence (§4.5).

Finding (detector `"suspect"`): id `suspect-class:{class}`; title_plain e.g. "1.2M `Session` objects keep 900 MB
alive; most are held through `SessionRegistry.byUser`"; evidence Class(…), Count("instances"), up to 3 Routes,
Object(one sample instance) so the existing Retention tab can draw it.

### 4.3 New citation: `Route`

```rust
Citation::Route {
    hops: Vec<RouteHop>,    // root first; RouteHop { class_name, field: Option<String>, root_kind: Option<String> }
    matched: u64,           // paths in this group
    sampled: u64,           // paths looked at
}
```
No object ids in hops (a group spans many objects). Consumers:
- UI `Evidence` renders it as one line: "22 of 50: Thread → `SessionRegistry.byUser` → `HashMap.table` →
  `Session`". Class and field names go through `visibleText`.
- The export renders the same line.
- The AI compact format adds a `routes` table, with class names labelled untrusted like every other class name.
- `verify.rs` and CSV ignore it unless they already match exhaustively; then they get an arm that does nothing.

### 4.4 Merge

After all detectors run, in `run_with`, before sorting:
- A suspect **matches** a rule's finding when the rule cites:
  - (Object) any object on the suspect's chain (candidate through accumulation point), or an object whose
    dominator chain reaches the **accumulation point** within 64 hops (via `immediate_dominator`). Only the
    accumulation point counts for this ancestor test, never the candidate, so a class loader holding everything
    does not swallow every rule;
  - (Class) the class-group suspect's class, or the object suspect's top piled-up class;
  - (Field) the same holder class and field name, ignoring `is_static`.
  The cost is bounded: a few dozen findings × their citations × at most 64 lookups.
- On a match: append the suspect's evidence the rule lacks (no duplicate citation), keep the rule's id, detector,
  titles, fix and severity (take the higher severity of the two), take the larger `retained_bytes`, and drop the
  suspect. Set the merged finding's confidence to High (§4.5).
- A suspect that matches nothing stays as its own finding.
- Two suspects never merge with each other; one suspect merges into at most one rule finding (the most severe,
  then largest).

### 4.5 Confidence

```rust
pub enum Confidence { High, Medium, Low }   // serialised lowercase
// on Finding:
pub confidence: Confidence,
pub confidence_why: String,                // plain, one line, no heap text
```

| Case | Confidence | Reason shown |
|---|---|---|
| Retention unavailable for this run | Low | "Retained sizes weren't available, so sizes are estimates." |
| Rule finding merged with a suspect | High | "A known pattern and the memory layout point at the same place." |
| `engine-waste` (exact counts) | High | "Counted directly from every object." |
| Any other rule alone | Medium | "Matches a known pattern; the memory layout doesn't single it out." |
| Suspect alone | Medium | "The memory layout points here; no known pattern explains it yet." |
| Sampled or cut short (per-key-duplication sample, suspects' 10 000-children cap, grouped paths that hit the 10 s deadline) | one step lower, at least Low | the row's reason plus " Based on a sample." |

Confidence never changes severity or sort order.

### 4.6 Under-filled collections (waste rule)

In `engine_waste`, next to the empty-collection count:
- `ArrayList` with `size > 0` and `size * 2 < elementData.length`.
- `HashMap` / `LinkedHashMap` with `size > 0` and `size * 4 < table.length` (the default load factor already
  leaves 25 % free).
Wasted bytes = unused slots × reference size. One finding `engine-waste:underfilled-collections`, same
"worth it" threshold (≥ 1 % of total) and severity rule as the other waste findings, new `fixes::UNDERFILLED`
(size it when you create it, or call `trimToSize`).

### 4.7 Where it shows

- `Finding` gains `confidence` and `confidence_why`; `Citation` gains `Route`; `DETECTOR_VERSION` becomes 2.
- Findings list row and the detail header show "Confidence: High" as text (not colour only), with the reason on
  the next line in the detail.
- Export: a Confidence column in the summary table and the reason under each finding.
- AI: the compact format and the JSON evidence carry `confidence`; the playbook gains one line: weigh
  engine confidence, never restate a Low finding as certain. `PLAYBOOK_VERSION` becomes `"oom-2"`.
- MCP `list_findings` / `get_finding` return the new fields as they are.
- Mock IPC gets one suspect, one merged finding and one Route so the UI and e2e can show them.

## 5. Constraints

- Own engine: written from the public HPROF format and published algorithms; nothing under `tools/`.
- Every read bounds-checked; a malformed dump returns `HeapError`, never panics; the detector runs isolated like
  the others (a failure marks only `suspect`).
- Titles carry class and field names and sizes only, never String values or thread names.
- No new dependencies.
- Thresholds above are constants in `rules.rs` (or a new `suspects.rs` next to it) so phase 3 can tune them
  against MAT.

## 6. Left to the builder

- Whether suspects live in `rules.rs` or a new `detect/suspects.rs` (it is ~300 lines, so probably the latter).
- The exact JDK-plumbing skip list beyond the three in §4.1, as long as it stays short and is tested.
- How Route lines wrap in the UI.
- Test dumps: build them in memory with the existing `DumpBuilder` (one object accumulation, one class group with
  two routes, one under-filled list and map, one case where `static-collection` and a suspect merge).
