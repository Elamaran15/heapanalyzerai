# Sub-project A: retention engine: design

**Status:** for founder review. **Date:** 2026-10-30. **Branch:** `claude/feat-a-retention-bed205`.
**Brief:** [MVP roadmap](2026-10-30-mvp-completion-roadmap-design.md) §3–§7, PRD FR-ENG-02, FR-ENG-03, FR-ENG-15,
architecture doc 03 v2 §3.2–§3.4, reserved IPC in [UI proposal §11](../../ui/UI-REDESIGN-PROPOSAL.md).

## 1. Goal and success criteria

The engine answers three questions about any object in a dump:
- what it keeps alive (its **retained size** and its **dominator-tree children**);
- what keeps it alive (the **shortest GC-root paths**, with a field name on every hop);
- which classes hold the most memory (**class-level retained aggregation**).

It answers them inside the ≤ 40 B/object RAM budget of FR-ENG-15. The engine is exposed to sub-projects B and C
through `heap-core` functions and three Tauri commands.

Done means:
- the engine API (§6), the Tauri commands `dominators`, `retained_sizes` and `retention_paths`, the TS types, the
  `api.ts` wrappers and the dev mock exist;
- tests on synthetic in-memory dumps check known dominators, retained sizes and paths;
- every CI gate passes (roadmap §6.5);
- a PR to `main` is open.

**Founder decisions taken in brainstorming:**
- *Memory model:* hybrid (option A), recommended by A's session and accepted by the founder: "choose the best for
  the product".
- *Smaller calls:* the founder delegated the rest to A. Each one is marked **[A's call]** below so it can be
  overridden in review.

## 2. Scope

**In:**
- the object graph, including class mirrors and GC roots;
- the dominator tree, retained sizes and class-level retained sizes;
- shortest GC-root paths, strong references by default with a weak-only fallback;
- the Tauri commands and their TS and mock counterparts.

**Out:**
- the findings, retention-graph and dominator-tree UI (C);
- detectors (B);
- progress reporting and cancel for this build (H owns `OpenOptions`; §9 leaves a hook);
- CLI and MCP output of retained sizes;
- the oracle comparison against MAT (a manual corpus check, not a CI gate).

## 3. The object graph

**Nodes.** The engine uses `u32` node numbers:
- `0` is a virtual root;
- `1..=O` are the index's objects, in `Index::objects` order, which is sorted by id;
- `O+1..=O+C` are the class mirrors, in `Index::classes` order.

A dump with more than `u32::MAX - 1` nodes returns `HeapError::Unsupported` with a plain message.

**Edges.** Edges are never stored outbound. The successors of a node are decoded on demand from the memory-mapped
dump, and `succ(v, k)` returns the k-th successor in O(1) plus one id lookup:

| Node | Successors, in order |
|---|---|
| virtual root | every recorded GC-root object |
| instance | its class mirror, then each `Object` field in `field_layout` order |
| object array | its class mirror, then each non-null element |
| primitive array | none |
| class mirror | its superclass mirror, its class loader, then each `Object`-typed static field |

**Lookups.**
- Each class gets a precomputed list of reference-field byte offsets. This makes the k-th reference of an instance
  a direct read, and the cost is per class, not per object.
- An id is resolved to a node by binary search over `objects`, then through `class_by_id`.
- Ids that resolve to nothing (dangling or damaged references) are skipped and counted. The count appears in the
  retention summary's warnings.

**Weak references.** A class is a *weak kind* if its superclass chain reaches `java.lang.ref.WeakReference`,
`SoftReference` or `PhantomReference`. The `referent` field of a weak-kind instance is a *weak edge*.
`FinalReference` and `Finalizer` stay strong: an object waiting for finalisation really is alive.
- **Dominators use all edges, weak ones included [A's call].** This matches how the common analysers compute retained
  size, so the ±2 % parity target in doc 03 §7 is reachable. A soft-reference cache also shows its real cost, which
  is a classic OOM cause.
- **Paths exclude weak edges by default**, as FR-ENG-03 requires.

**Unreachable objects.** Objects that no root reaches are garbage that has not been collected yet. They have no
dominator, `retained_size` returns `None` for them, and the summary reports how many there are and how many bytes
they take.

**Hooks in `index.rs`.** The only change to existing behaviour is that the parser now records a little more:
- `Index::roots: Vec<(u64, u8)>`: the object id and the sub-record tag of every root sub-record, Android ones
  included. It is sorted by id at the end of `build`. Roots number in the thousands to millions, so the cost is
  negligible.
- `ClassInfo::loader_id: u64`, read from the CLASS_DUMP record that `parse_class_dump` already parses.

`gc_roots`, `thread_roots` and `java_frame_roots` are unchanged.

## 4. Algorithm: Semi-NCA

The dominator algorithm is **Semi-NCA** (Georgiadis, Tarjan and Werneck, *Finding dominators in practice*, JGAA
2006). It builds on the semidominator computation of Lengauer and Tarjan (*A fast algorithm for finding dominators in
a flowgraph*, TOPLAS 1979). We implement it ourselves from the papers.

1. An iterative DFS from the virtual root assigns preorder numbers and DFS-tree parents.
2. For vertices in reverse preorder, it computes semidominators over the predecessors, using `eval` with path
   compression and no buckets.
3. For vertices in preorder, it computes `idom(v)`: start at `parent(v)` and climb idoms while the value is greater
   than `semi(v)`. This is the "nearest common ancestor" step.

**Why Semi-NCA:**
- **Versus full Lengauer–Tarjan with balanced linking:** that version needs `size`, `child` and `bucket` arrays, at
  +8–12 B/node, which breaks the budget. The GTW paper measures Semi-NCA as the fastest in practice on large graphs,
  with simpler code. Its worst case of O(n²) in the NCA step does not appear on real graphs. A test with a 1-million-node
  chain guards against it.
- **Versus Cooper–Harvey–Kennedy (CHK):** CHK iterates until nothing changes, and the number of passes grows with how
  tangled the graph is. Heap graphs have long chains and many cycles, and every pass would re-decode every edge from the
  dump. CHK also needs reverse postorder plus predecessors, so it uses no less memory. Doc 03's "CHK, or LT if
  benchmarks demand" is refined here to Semi-NCA, which is an LT-family algorithm.

**Retained sizes.** `idom(v)` is always a DFS ancestor of `v`, so its preorder number is smaller. One pass in reverse
preorder computes every retained size with no tree walk:

```
retained[v] += shallow(v)
retained[idom[v]] += retained[v]
```

The virtual root's retained size is the reachable total.

**Class-level aggregation.** A class's retained size is the sum of `retained[v]` over its instances `v` that have no
strict dominator of the same class. This equals "the retained set of all instances" without ever counting twice
(doc 03 §3.5: max, never sum, across *related* classes is a detector concern for B). It is computed in O(n) in one
iterative DFS over the dominator tree:
- a per-class counter goes up on entry and down on exit;
- `v` counts when its class's counter is 0 on entry.

Class keys match the histogram: the class index, `PRIM_BASE + t` for primitive arrays, and `java.lang.Class` for
mirrors.

## 5. Memory: hybrid storage (FR-ENG-15)

**Rule:** at every phase, anonymous (resident) memory stays ≤ 40 B per node, including today's 24-byte `ObjEntry`.
Anything per-node or per-edge beyond that goes into **memory-mapped scratch files**, which are file-backed pages that the
OS can evict.

Scratch files hold node numbers and counts only, never heap bytes or strings, so they carry no heap content.
- **Location:** `std::env::temp_dir()/heapai-retention-<pid>-<seq>/`.
- **Cleanup:** they are deleted on drop (maps are unmapped first, as Windows requires).
- **Later:** once H's workspace helper lands, they move there, and D's purge covers them.

| Phase | Resident beyond the 24 B index | Scratch files |
|---|---|---|
| 1. DFS | `pre[node]` 4 + `parent[pre]` (kept in the `idom` array) 4 = **32 B** | `vertex[pre]→node` 4 B/node; DFS stack `(node, k)` 8 B × depth (bounded by n) |
| 2. Predecessor CSR | the same, **32 B** | `pred_off` 8 B/node and `pred` 4 B/edge, in preorder numbers, from reachable sources only (count, prefix-sum, fill) |
| 3. Semidominators | `pre` freed; `semi`, `label`, `ancestor` 12 + `idom` 4 = **40 B** | reads `pred` |
| 4. NCA | `label` and `ancestor` freed; `semi` + `idom` = **32 B** | none |
| 5. Retained | `semi` freed; `idom` 4 + `retained` 8 + `pre` (rebuilt from `vertex`) 4 = **40 B** | reads `vertex` |
| 6. Dominator children | **40 B** | `dom_off` 8 B/node and `dom_child` 4 B/node, each list sorted by retained size, largest first |
| 7. Class aggregation | **40 B**, plus per-class counters (per class, not per node) | DFS stack, reused |
| Steady state | `pre` + `idom` + `retained` = **16 → 40 B** | `vertex`, `pred_*`, `dom_*` |

- **Disk:** about 32 B/node + 4 B/edge, so roughly 40–45 B/object on real heaps. That is about 1 GB for 25 M objects.
  The build checks free space first and returns a clear `HeapError` if there is not enough.
- **Retained sizes stay `u64`.** A dump of a few huge arrays can exceed 32 GiB, so a 32-bit scaled size would be
  wrong.
- **H's RAM pre-check:** H can keep using 40 B/object. A will tell H that retention also needs disk, at about
  45 B/object.

## 6. Engine API (`heap-core`): the contract to B and C

All of it lives in `crates/heap-core/src/retention/`; `lib.rs` adds `pub mod retention` and the `HeapDump` methods
below.

The work is lazy. The first call to any of these methods builds the graph:
- `HeapDump` is shared as an `Arc`, so the result is cached in a `OnceLock`;
- opening a dump stays as fast as today.

The cache has two parts:
- the **graph** (`pre`, `idom`, `vertex`, `pred_*`), which does not depend on sizes;
- the **sizes** (`retained`, `dom_*`, class totals), which `set_size_model` resets and rebuilds from the graph with
  phases 5–7 only.

```rust
pub fn retained_size(&self, id: u64) -> Result<Option<u64>>;           // None: unknown id or unreachable
pub fn dominator_children(&self, parent: Option<u64>, offset: usize, limit: usize)
    -> Result<DominatorPage>;                                          // parent None: children of the virtual root
pub fn retention_paths(&self, id: u64, max_paths: usize) -> Result<RetentionPaths>; // max_paths clamped to 1..=10
pub fn class_retained(&self) -> Result<Vec<ClassRetained>>;           // largest first
pub fn retention_summary(&self) -> Result<RetentionSummary>;

pub struct DominatorPage { pub rows: Vec<DominatorRow>, pub total: usize }
pub struct DominatorRow {
    pub id: u64,               // object id, or class id for a mirror
    pub class_name: String,
    pub kind: ObjectKind,      // "instance" | "object_array" | "primitive_array" | "class"
    pub shallow_bytes: u64,
    pub retained_bytes: u64,
    pub child_count: u32,
}
pub struct RetentionPaths { pub paths: Vec<Vec<PathHop>>, pub weak_only: bool, pub truncated: bool }
pub struct PathHop {
    pub object: u64,
    pub class_name: String,
    pub field: Option<String>,     // the field in the PREVIOUS hop that points here; None on the root hop
    pub root_kind: Option<String>, // set on the root hop only: "thread local", "JNI global", "sticky class", …
}
pub struct ClassRetained { pub class_name: String, pub objects: u64, pub shallow_bytes: u64, pub retained_bytes: u64 }
pub struct RetentionSummary {
    pub reachable_objects: u64, pub reachable_bytes: u64,
    pub unreachable_objects: u64, pub unreachable_bytes: u64,
    pub dangling_refs: u64, pub build_ms: u128, pub warnings: Vec<String>,
}
```

`ObjectKind` is the existing `heap_core` enum. The other types live in `retention/` and derive `Serialize` with
snake_case fields, matching the existing IPC style.

**Refinements to the roadmap §5 contract.** Every name is kept and fields are only added; I will flag these in the
PR:
- `retained_size` returns `Result<Option<u64>>`, not `u64`, so that unknown and unreachable objects are told apart.
- `PathHop` gains `root_kind`, and `field` is optional because the root hop has no incoming field.
- `RetentionPaths` gains `truncated`.
- `class_retained` and `retention_summary` are added.

**Field names on hops.** For a hop `p → c`, the engine decodes `p`'s references and names the first slot that holds
`c`:
- an instance field name;
- `[i]` for an array element;
- `static NAME` for a static field;
- `<class>`, `<super>` or `<loader>` for the implicit edges.

Field names come from the dump, so they are untrusted text. The UI already renders them as text only.

## 7. Retention paths (FR-ENG-03, within 200 ms)

The engine runs a backward BFS from the target over the `pred` scratch CSR:
- **Visited set:** a `HashSet<u32>`, so its memory is proportional to what is visited, never per node.
- **Roots:** a predecessor equal to the virtual root means the current node is a GC root. Its root hop is labelled
  from `Index::roots`.
- **Strong references by default:** an inbound edge from a weak-kind instance is skipped when `referent` is its only
  slot pointing at the child.
- **Several paths:** BFS continues level by level until it has `max_paths` paths that end at distinct roots. BFS
  order makes each one a shortest path to its root.
- **Weak fallback:** if no strong path exists, BFS reruns with weak edges allowed and `weak_only = true`.
- **Bounds:** at most 2 M visited nodes and a 200 ms deadline per call. If either is hit, the engine returns the
  paths found so far with `truncated = true`.
- **The first call** also pays for the one-off graph build. The 200 ms target applies after that build, as doc 03
  §7 says ("via stored inbound edges").

## 8. Tauri commands, TS types, mock

| Command | Arguments | Returns |
|---|---|---|
| `dominators` | `parent: number \| null, offset, limit` (limit clamped to ≤ 1000) | `{ rows: DominatorRow[]; total: number }` |
| `retained_sizes` | `ids: number[]` (≤ 500) | `{ id; retained_bytes: number \| null }[]` |
| `retention_paths` | `object_id, max_paths` (≤ 10) | `{ paths: PathHop[][]; weak_only; truncated }` |

- **Rust side:** each command runs on the existing `blocking(...)` helper in `src-tauri/src/lib.rs` and is appended
  to `generate_handler!`.
- **TS side:** `ipc/types.ts` gets `DominatorRow`, `PathHop`, `RetentionPaths` and `RetainedSize`, and `ipc/api.ts`
  gets `dominators`, `retainedSizes` and `retentionPaths`. Both changes are appends only.
- **Mock:** `dev/mockIpc.ts` serves a small, fixed dominator tree and two paths, one strong and one `weak_only`, so
  that C can build against it.
- **UI proposal:** §11 is updated where shapes were refined.

## 9. Errors, robustness, limits

- **Bounds:** every dump read goes through `Reader` (bounds-checked). A damaged record or reference only drops that
  edge and is counted.
- **No panics:** building a graph from a truncated dump gives partial results, and the summary warnings say so.
- **Input limits:** too many nodes, or not enough disk space, return `HeapError::Unsupported` with plain guidance.
- **Progress hook:** the build is one function with a `&dyn Fn(Phase, done, total)` hook, default no-op. H can
  connect progress and cancel there later.
- **Speed:** phases 1–2 decode every edge twice and do one binary search per edge. The target is ≤ 2.5 s per
  million objects for parse, index and dominators together (doc 03 §7). A `#[ignore]` benchmark test on a generated
  5-million-object dump checks it.
- **Shortcut:** phases 1–2 are single-threaded. They become parallel (rayon, which is already a dependency) if the
  benchmark misses the target.

## 10. Testing

Tests extend `crates/heap-core/tests/` with the existing in-memory HPROF writer. Each synthetic dump has a
hand-computed expected answer:

1. A diamond (`root→A→{B,C}→D`): `idom(D) = A`, and retained(A) includes all four objects.
2. Shared versus exclusive children: retained(A) excludes an object that a second root also reaches.
3. A cycle under one root: the whole cycle is dominated by its entry.
4. A static field holding a list: the class mirror dominates the list. The path hop reads `static CACHE`.
5. A weak reference: the dominators include the referent. The path to it is `weak_only = true` when the weak
   reference is the only holder, and a strong path wins when both exist.
6. Array elements: the hop reads `[3]`.
7. An unreachable object: `retained_size` is `None`, and the summary counts it.
8. Class aggregation: nested same-class instances (a linked list) are counted once.
9. Changing the size model changes retained sizes but not idoms.
10. Paging: `dominator_children` offset and limit, and child order (largest first).
11. Damage: a dangling reference and a truncated dump both give a result with warnings, never a panic.
12. A 1-million-node chain: no recursion, completes, and the depth is right.
13. A small pseudo-random graph, checked against a plain quadratic dominator algorithm (iterative data-flow sets)
    in the test.

The UI side gets a vitest test for the `api.ts` wrappers against the mock, and an e2e smoke test that the mock
answers the three commands.

## 11. Files

- **New** `crates/heap-core/src/retention/`:
  - `mod.rs`: the cache, the public API and its types;
  - `graph.rs`: node numbering, `succ(v, k)`, weak kinds, hop naming;
  - `scratch.rs`: fixed-size mmap-backed `u32`/`u64` arrays in a temp directory;
  - `dominators.rs`: DFS, predecessor CSR, Semi-NCA, retained sizes, dominator children, class aggregation;
  - `paths.rs`: the backward BFS.
- **Small edits:**
  - `index.rs`: `roots`, `loader_id`;
  - `lib.rs`: `pub mod`, cache fields, reset in `set_size_model`, `HeapDump` methods;
  - `src-tauri/src/lib.rs`: three commands, appended;
  - `ipc/types.ts`, `ipc/api.ts`, `dev/mockIpc.ts`: appends;
  - `docs/ui/UI-REDESIGN-PROPOSAL.md` §11: the refined shapes.
- **No new dependencies:** `memmap2` and `rayon` are already used.
