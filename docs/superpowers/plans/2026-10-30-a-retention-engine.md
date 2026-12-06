# Retention engine (sub-project A) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add dominator tree, retained sizes, class-level retained sizes and shortest GC-root paths to `heap-core`,
and expose them through three Tauri commands with TS types, `api.ts` wrappers and the dev mock.

**Architecture:**
- **Graph:** a `u32` node graph (a virtual root, then the objects, then the class mirrors). Its successors are decoded
  on demand from the memory-mapped dump.
- **Dominators:** Semi-NCA. Only the per-node arrays stay in RAM (`pre`, `idom`, `retained`). Predecessors, the
  vertex order, DFS stacks and dominator children live in memory-mapped scratch files.
- **Cache:** results are computed lazily and cached on `HeapDump` in two parts. The graph part does not depend on
  sizes; the sizes part is reset by `set_size_model`.

**Tech Stack:** Rust 2024 (`memmap2`, `rayon`, `serde`, `thiserror`, all already dependencies). Tauri 2.
React/TS with vitest and Playwright.

**Spec:** `docs/superpowers/specs/2026-10-30-a-retention-engine-design.md`. Read §3–§7 before any task.

## Global Constraints

- **Memory:** resident memory beyond the 24 B `ObjEntry` must not exceed 16 B per node in any phase (spec §5 table).
  Per-edge data, or any per-node array beyond that, goes into a `scratch.rs` array.
- **Safety:** every dump read goes through `format::Reader` (bounds-checked). Malformed input returns a `HeapError`
  or a counted skip, never a panic, and there is no recursion on graph depth.
- **Dependencies:** none may be added (`cargo deny check` must stay green).
- **Shared files are append-only:**
  - `crates/heap-core/src/lib.rs` (new items at the end of the `pub mod` list, the struct, `open`, `set_size_model`
    and the `impl`);
  - `apps/desktop/src-tauri/src/lib.rs` (`generate_handler!`);
  - `ipc/api.ts`, `ipc/types.ts` and `dev/mockIpc.ts`.

  Never reorder or reformat other code in these files.
- **Comments** explain *why* and are short. Use rustfmt defaults.
- **Never** commit `*.hprof` or anything under `testing/dumps/`, and never open `tools/`.
- **No copying:** the dominator code is written from the Lengauer–Tarjan (1979) and Georgiadis–Tarjan–Werneck (2006)
  papers, never from another analyser.
- **Commit trailer:** `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- **Gates (run in Task 9):**
  - `cargo fmt --check`;
  - `cargo clippy --workspace --all-targets -- -D warnings`;
  - `cargo test --workspace`;
  - `cargo deny check`;
  - `cd apps/desktop && pnpm build && pnpm test && pnpm e2e`;
  - `bash .github/scripts/hygiene.sh`.

## Review Focus

1. **A 1M-element object array:** the DFS must cost O(1) per slot. `succ(v, k)` reads slot k directly and never
   decodes the whole array. Tested in Task 4 (`big_array_is_linear`).
2. **The same object rooted several times, or rooted under several root kinds:** this must not panic or count
   twice. Tested in Task 4 (`duplicate_roots`).
3. **A field holding a `Class` object, and an object that points to itself:** a field value that is a class id must
   resolve to the mirror node. Tested in Task 3 (`field_to_class_and_self_ref`).
4. **4-byte-id dumps (32-bit JVMs):** every offset uses `id_size`. Tested in Task 3 (`id_size_4_graph`).
5. **The first call from two threads at once, an empty dump, and calls after `set_size_model`:** no deadlock, no
   panic, and consistent answers. Tested in Task 6 (`concurrent_first_use`, `empty_dump`).

---

### Task 1: Index hooks and the in-crate test dump builder

**Files:**
- Modify: `crates/heap-core/src/index.rs`
  - add `pub roots: Vec<(u64, u8)>` to `Index`;
  - add `pub loader_id: u64` to `ClassInfo`, set in `class_slot` (0) and in `parse_class_dump`. The loader is the
    id at `p0 + 2*isz + 4`, right after the super id.
- Modify: `crates/heap-core/src/error.rs`: append `#[error("cannot compute retention: {0}")] Retention(String)`.
- Modify: `crates/heap-core/src/lib.rs`: append `pub mod retention;`.
- Create: `crates/heap-core/src/retention/mod.rs`, containing only `#[cfg(test)] pub(crate) mod testdump;` for now.
- Create: `crates/heap-core/src/retention/testdump.rs` (`#[cfg(test)]` only).

**Interfaces:**
- Produces: `Index::roots`, a list of `(object id, root sub-record tag)` for every root sub-record, including the
  Android root tags. It is sorted by id with `sort_unstable` at the end of `build`. Duplicates are kept.
- Produces: `ClassInfo::loader_id: u64`.
- Produces the test builder, used by every later task's tests:

```rust
pub(crate) struct DumpBuilder { /* id_size, records, next_id */ }
impl DumpBuilder {
    pub fn new(id_size: usize) -> Self;                       // "JAVA PROFILE 1.0.2", ids 4 or 8 bytes
    /// LOAD_CLASS + CLASS_DUMP. Fields are (name, BasicType tag); statics are Object-typed (name, value id).
    pub fn class(&mut self, name: &str, super_id: u64, loader: u64,
                 fields: &[(&str, u8)], statics: &[(&str, u64)]) -> u64;   // returns class id
    /// INSTANCE_DUMP; `values` has one entry per field in field_layout order (prims written as 0-padded).
    pub fn instance(&mut self, class: u64, values: &[u64]) -> u64;
    pub fn obj_array(&mut self, array_class: u64, elems: &[u64]) -> u64;
    pub fn prim_array(&mut self, elem_tag: u8, len: u32) -> u64;
    pub fn root(&mut self, sub_tag: u8, id: u64);             // writes the right body size per tag
    pub fn bytes(&self) -> Vec<u8>;
    pub fn open(self) -> crate::HeapDump;                     // open_bytes(&self.bytes())
}
/// Writes `bytes` to a unique temp file and opens it (also used for deliberately truncated dumps).
pub(crate) fn open_bytes(bytes: &[u8]) -> crate::HeapDump;
```

Object ids are allocated with a stride of 16 starting at `0x1000`. Class ids come from a separate range starting at
`0x100`. Instances are written after their `CLASS_DUMP`.

- [ ] **Step 1: Write failing tests in `testdump.rs`:**
  - `index_records_every_root`: one root each of `ROOT_JNI_GLOBAL`, `ROOT_STICKY_CLASS` (on a class id) and
    `ROOT_JAVA_FRAME`, plus a duplicate `ROOT_JNI_GLOBAL`. Assert that `dump.index.roots.len() == 4`, that the list
    is sorted by id, and that the tags match.
  - `class_dump_records_loader`: a class with `loader = 0x777`. Assert that
    `dump.index.class(cid).unwrap().loader_id == 0x777`.
- [ ] **Step 2:** Run `cargo test -p heap-core retention::testdump`. Expected: FAIL to compile (`roots` and
  `loader_id` don't exist).
- [ ] **Step 3:** Implement the index hooks and the builder.
- [ ] **Step 4:** Run `cargo test -p heap-core`. Expected: all PASS, including the existing `tests/synthetic.rs`.
- [ ] **Step 5:** Commit: `feat(heap-core): record all GC roots and class loaders for retention`.

---

### Task 2: Scratch arrays (`scratch.rs`)

**Files:**
- Create: `crates/heap-core/src/retention/scratch.rs` (with unit tests).
- Modify: `crates/heap-core/src/retention/mod.rs`: add `mod scratch;`.

**Interfaces:**
- Produces:

```rust
pub(crate) struct Scratch { dir: PathBuf }           // std::env::temp_dir()/heapai-retention-<pid>-<seq>
impl Scratch {
    pub fn new() -> Result<Scratch>;
    /// Zero-filled, file-backed array of `len` elements (len 0 allowed).
    pub fn array<T: Elem>(&self, name: &str, len: usize) -> Result<MmapVec<T>>;
}
impl Drop for Scratch { /* remove_dir_all, best effort */ }
pub(crate) trait Elem: Copy + Default + 'static {}   // sealed; impl for u32 and u64 only
pub(crate) struct MmapVec<T: Elem> { /* MmapMut, len */ }
impl<T: Elem> std::ops::Deref for MmapVec<T> { type Target = [T]; }
impl<T: Elem> std::ops::DerefMut for MmapVec<T> {}
```

**Why `array` writes zeros first:** it allocates the file by writing zeros in 1 MiB chunks before mapping it. Disk
full then fails as an `io::Error` mapped to `HeapError::Retention("not enough disk space for retention scratch
files (needs ≈ N MB in <dir>)")`. Without this, a write into a mapped page with no disk behind it crashes the
process.

**Drop order:** structs that own `MmapVec`s must declare their `Scratch` field **last**, so that the maps are dropped
before the directory is removed. Windows can't delete a mapped file. Document this with a one-line comment on
`Scratch`.

- [ ] **Step 1: Write failing tests:**
  - `arrays_are_zeroed_and_writable`: an array of 1000 `u64`, all 0; write `a[999] = 7` and read it back.
  - `zero_len_ok`: `array::<u32>("e", 0)` gives `len() == 0`.
  - `dir_removed_on_drop`: build a `Scratch` with one array, record `dir`, drop both, and assert `!dir.exists()`.
- [ ] **Step 2:** Run `cargo test -p heap-core retention::scratch`. Expected: FAIL to compile.
- [ ] **Step 3:** Implement. The slice view comes from the map pointer, with a `// SAFETY:` comment stating:
  page-aligned, `len * size_of::<T>()` bytes, and exclusively owned.
- [ ] **Step 4:** Run the same command. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(heap-core): mmap-backed scratch arrays for retention`.

---

### Task 3: The object graph (`graph.rs`)

**Files:**
- Create: `crates/heap-core/src/retention/graph.rs` (with unit tests).
- Modify: `crates/heap-core/src/lib.rs`: make `reader()`, `mirror_base()` and `mirror_size()` `pub(crate)`. This is
  a visibility change only.

**Interfaces:**
- Consumes: `Index::roots`, `ClassInfo::loader_id` (Task 1), and `DumpBuilder` (Task 1).
- Produces. `Graph` owns its data and takes the dump as a parameter, so it can be cached inside `HeapDump`:

```rust
pub(crate) const ROOT: u32 = 0;
pub(crate) struct Graph { /* per class: ref byte offsets, referent slot, static ref ids; weak flag; roots (sorted, deduped ids) */ }
impl Graph {
    pub fn new(d: &HeapDump) -> Result<Graph>;                 // Err(Unsupported) if nodes > u32::MAX - 1
    pub fn node_count(&self) -> u32;                           // 1 + objects + classes
    pub fn node_of_id(&self, d: &HeapDump, id: u64) -> Option<u32>;   // objects first, then class_by_id
    pub fn id_of(&self, d: &HeapDump, v: u32) -> u64;          // ROOT -> 0
    pub fn out_degree(&self, d: &HeapDump, v: u32) -> u32;
    /// k-th successor; None for a null or dangling slot. O(1) plus one id lookup.
    pub fn succ(&self, d: &HeapDump, v: u32, k: u32) -> Option<u32>;
    pub fn is_weak_slot(&self, d: &HeapDump, v: u32, k: u32) -> bool;
    pub fn slot_name(&self, d: &HeapDump, v: u32, k: u32) -> String;  // "next", "[3]", "static CACHE", "<class>", "<super>", "<loader>"
    pub fn shallow(&self, d: &HeapDump, v: u32) -> u64;        // ROOT -> 0; mirrors -> mirror_size
    pub fn class_name(&self, d: &HeapDump, v: u32) -> String;  // mirrors -> "java.lang.Class"
    pub fn kind(&self, d: &HeapDump, v: u32) -> crate::inspect::ObjectKind;
    /// Histogram-compatible class key: class index, PRIM_BASE + t, or u32::MAX for mirrors (java.lang.Class).
    pub fn class_key(&self, d: &HeapDump, v: u32) -> u32;
}
```

**Slot layout** (spec §3):

| Node | Slots |
|---|---|
| `ROOT` | k indexes the roots |
| instance | k = 0 is its class mirror; k ≥ 1 are the `Object` fields in `field_layout` order |
| object array | k = 0 is its class mirror; k ≥ 1 is element k − 1 |
| class mirror | k = 0 is the super mirror, k = 1 the loader, k ≥ 2 the `Object` statics |
| primitive array | none (degree 0) |

**Weak classes:** a class is weak if its super chain (bounded at 256 steps, like `field_layout`) contains
`java.lang.ref.WeakReference`, `SoftReference` or `PhantomReference`. Its weak slot is the `referent` field declared
by `java.lang.ref.Reference`.

- [ ] **Step 1: Write failing tests:**
  - `instance_slots`: a class `Node{next: Object, val: int}`, with `a.next = b`. Assert:
    - `out_degree(a) == 2`;
    - `succ(a, 0)` is the mirror of `Node`;
    - `succ(a, 1) == node(b)`;
    - `slot_name(a, 1) == "next"`;
    - `slot_name(a, 0) == "<class>"`.
  - `array_and_static_slots`: an `Object[]` of `[x, 0, y]` gives `succ(arr, 2) == None`, `succ(arr, 3) == node(y)`
    and `slot_name(arr, 3) == "[2]"`. A class with static `CACHE = list` gives `slot_name(mirror, 2) ==
    "static CACHE"`.
  - `weak_slot`: the classes `java.lang.ref.Reference{referent, queue}`, `java.lang.ref.WeakReference extends
    Reference` and `MyRef extends WeakReference`. On a `MyRef` instance, `is_weak_slot` is true for the referent slot
    and false for the queue slot. A `java.lang.ref.FinalReference` subclass is not weak.
  - `field_to_class_and_self_ref`: a field holding a class id resolves to that mirror, and `o.self = o` gives
    `succ(o, 1) == node(o)`.
  - `dangling_slot_is_none`: a field holding `0xdead0` (no such object) gives `succ == None`.
  - `id_size_4_graph`: `DumpBuilder::new(4)` with the `instance_slots` setup gives the same assertions.
- [ ] **Step 2:** Run `cargo test -p heap-core retention::graph`. Expected: FAIL to compile.
- [ ] **Step 3:** Implement. Precompute per class, once in `Graph::new`, the byte offsets of its `Object` fields
  inside the instance data. Instance data starts at `e.offset + 1 + 2*isz + 8`. An offset past `e.count()` means the
  slot is `None`.
- [ ] **Step 4:** Run the same command. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(heap-core): object graph over the mmapped dump`.

---

### Task 4: DFS, predecessors and Semi-NCA dominators (`dominators.rs`, graph part)

**Files:**
- Create: `crates/heap-core/src/retention/dominators.rs` (with unit tests).

**Interfaces:**
- Consumes: `Graph` (Task 3), `Scratch` and `MmapVec` (Task 2).
- Produces:

```rust
pub enum Phase { Dfs, Predecessors, Dominators, Sizes }          // pub, re-exported from retention
pub(crate) struct DomGraph {
    pub pre: Vec<u32>,            // node -> preorder; u32::MAX = unreachable; pre[ROOT] = 0
    pub idom: Vec<u32>,           // by preorder; idom[0] = 0
    pub vertex: MmapVec<u32>,     // preorder -> node, len = reachable
    pub pred_off: MmapVec<u64>,   // by preorder, len = reachable + 1
    pub pred: MmapVec<u32>,       // predecessor preorder numbers (reachable sources only; duplicates allowed)
    pub dangling: u64,            // None slots that held a non-zero id
    scratch: Scratch,             // last: maps drop first
}
pub(crate) fn build_graph(g: &Graph, d: &HeapDump, progress: &dyn Fn(Phase, u64, u64)) -> Result<DomGraph>;
pub(crate) fn idom_node(dg: &DomGraph, v: u32) -> Option<u32>;   // test/helper: node-level idom, None if unreachable or ROOT
```

**Algorithm** (spec §4–§5; resident memory follows the spec table):
1. **DFS.** An iterative preorder walk from `ROOT`, with a scratch stack of `(node, next_k)` pairs: two `u32`
   arrays of length `node_count`, written as one `u64` pair per entry. It fills `pre`, `vertex`, and
   `idom[pre] = parent pre`. A `succ` result of `None` with a non-zero slot value increments `dangling`.
2. **Predecessors.** Count in-degrees into `pred_off` from every reachable source, prefix-sum them, then fill. Fill
   with a cursor copy of the offsets kept in a scratch `u64` array; `pred_off` must not be advanced.
3. **Semi-NCA.** Free `pre` first (`Vec::new()`), and rebuild it from `vertex` after step 4.

```text
semi[i]=i, label[i]=i, ancestor[i]=NONE for all i; parent = idom (from DFS)
for w in (1..n).rev():
    for v in preds(w): u = (v <= w) ? v : eval(v)   // eval with path compression on ancestor, min semi via label
                       semi[w] = min(semi[w], semi[label-of u])
    ancestor[w] = parent[w]                         // link
for w in 1..n: while idom[w] > semi[w]: idom[w] = idom[idom[w]]
```

`eval` must be iterative: use a scratch stack and two passes, with no recursion.

- [ ] **Step 1: Write failing tests**, each with a small `DumpBuilder` dump. Use node-level helpers that map object
  ids through `g.node_of_id`.
  - `diamond`: root→A, A→B, A→C, B→D, C→D. Assert `idom(D) == A`, `idom(B) == A` and `idom(A) == ROOT`.
  - `shared_child`: root→A→X and root→B→X. Assert `idom(X) == ROOT`.
  - `cycle`: root→A→B→C→A. Assert that `idom(B) == A` and `idom(C) == B`.
  - `unreachable`: Z is never referenced. Assert `pre[Z] == u32::MAX` and `idom_node(Z) == None`.
  - `static_holds_list`: class K has static `CACHE = L` and L→E. Assert that `idom(L) == mirror(K)` when only the
    mirror reaches L; K is rooted by a sticky-class root.
  - `duplicate_roots`: A is rooted twice, as JNI global and as Java frame. The build succeeds and `idom(A) == ROOT`.
  - `chain_1m`: 1,000,000 instances in a `next` chain, root on the head. Assert that the build completes and that
    `idom(n[k]) == n[k-1]` for k ∈ {1, 500_000, 999_999}.
  - `big_array_is_linear`: an `Object[]` of 1,000,000 slots that all point to one object O. The build completes,
    `idom(O) == arr`, and the time is under 5 s in debug.
  - `random_vs_naive`: a seeded xorshift picks a graph of 300 objects with 900 edges and 3 roots. Compare against a
    naive iterative data-flow algorithm written in the test: `Dom(v)` = {v} ∪ ⋂ `Dom(preds)`. Use 20 seeds.
- [ ] **Step 2:** Run `cargo test -p heap-core retention::dominators`. Expected: FAIL to compile.
- [ ] **Step 3:** Implement `build_graph` and `idom_node`.
- [ ] **Step 4:** Run `cargo test -p heap-core retention::dominators` (and once with `--release` for `chain_1m`).
  Expected: PASS.
- [ ] **Step 5:** Commit: `feat(heap-core): Semi-NCA dominators with disk-backed predecessors`.

---

### Task 5: Retained sizes, dominator children and class aggregation (`dominators.rs`, sizes part)

**Files:**
- Modify: `crates/heap-core/src/retention/dominators.rs`.

**Interfaces:**
- Consumes: `DomGraph` and `build_graph` (Task 4).
- Produces:

```rust
pub(crate) struct Sizes {
    pub retained: Vec<u64>,          // by preorder; retained[0] = reachable total
    pub dom_off: MmapVec<u64>,       // by preorder, len reachable + 1
    pub dom_child: MmapVec<u32>,     // child preorder numbers; each list sorted retained desc, then node id asc
    pub class_rows: Vec<ClassRetained>,  // largest retained first, then class_name
    pub reachable_bytes: u64,
    scratch: Scratch,                // last
}
pub(crate) fn build_sizes(g: &Graph, d: &HeapDump, dg: &DomGraph) -> Result<Sizes>;
```

`ClassRetained` is defined in `retention/mod.rs`; see Task 6 for its fields.

- **Retained sizes:** in reverse preorder, `retained[i] += shallow(vertex[i])`, then `retained[idom[i]] +=
  retained[i]`.
- **Class aggregation:** an iterative DFS over the dominator tree, with a scratch stack, keeps a per-class active
  counter (`HashMap<u32, u32>` keyed by `class_key`). Node `v` adds `retained[v]` to its class when the counter is 0
  on entry. The rows' `objects` and `shallow_bytes` count the reachable instances of that class. Mirror rows are
  named `java.lang.Class`.

- [ ] **Step 1: Write failing tests:**
  - `diamond_retained`: retained(A) = shallow(A + B + C + D), retained(B) = shallow(B), and retained(ROOT) = the sum
    over all reachable nodes.
  - `shared_child_excluded`: retained(A) = shallow(A); X is not included.
  - `children_sorted_and_counted`: ROOT has children with retained sizes 10, 30 and 20 (use prim arrays of
    different lengths). `dom_child` for ROOT is in the order 30, 20, 10.
  - `linked_list_class_once`: a chain of 3 `Node`s, each with a `byte[]` payload. The `Node` row's
    `retained_bytes` equals retained(head), so nested nodes are not counted again.
  - `size_model_changes_retained_not_idom`: build, switch `SizeModel::UNCOMPRESSED_64`, rebuild the sizes. A node
    with an `Object` field now has a larger retained size, and `idom` is identical.
- [ ] **Step 2:** Run `cargo test -p heap-core retention::dominators`. Expected: the new tests fail.
- [ ] **Step 3:** Implement `build_sizes`.
- [ ] **Step 4:** Run the same command. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(heap-core): retained sizes, dominator children, class-level retained`.

---

### Task 6: Public API on `HeapDump` (`retention/mod.rs`, `lib.rs`)

**Files:**
- Modify: `crates/heap-core/src/retention/mod.rs`.
- Modify: `crates/heap-core/src/lib.rs`. Append the fields, the reset and the methods:
  - add fields `retention_graph: OnceLock<std::result::Result<(retention::graph::Graph, DomGraph), String>>` and
    `retention_sizes: OnceLock<std::result::Result<Sizes, String>>`;
  - initialise both with `Default::default()` in `open`;
  - in `set_size_model`, add `self.retention_sizes = Default::default();`.

**Interfaces:**
- Consumes: Tasks 3–5.
- Produces the types and method signatures from **spec §6, verbatim**:
  - `retained_size`, `dominator_children`, `class_retained` and `retention_summary`. Task 7 adds
    `retention_paths`;
  - the structs `DominatorPage`, `DominatorRow`, `RetentionPaths`, `PathHop`, `ClassRetained` and
    `RetentionSummary`, each `#[derive(Debug, Clone, Serialize)]`.
- Also produces:
  - `pub fn build_retention(&self, progress: &dyn Fn(Phase, u64, u64)) -> Result<()>`, an eager build that H can
    call;
  - `#[derive(Debug, Clone, Serialize)] pub struct RetainedSize { pub id: u64, pub retained_bytes: Option<u64> }`;
  - `pub fn retained_sizes(&self, ids: &[u64]) -> Result<Vec<RetainedSize>>`, which returns one entry per id.
- Re-export from `lib.rs`: `pub use retention::{DominatorPage, DominatorRow, PathHop, Phase, RetainedSize,
  RetentionPaths, RetentionSummary, ClassRetained};`.

**Behaviour:**
- **Caching:** cached build errors are returned as `HeapError::Retention(msg)`.
- **`dominator_children`:**
  - `limit` is clamped to `1..=1000`;
  - an unknown or unreachable `parent` returns `Err(Retention("object #<hex> is not reachable from any GC root"))`;
  - `child_count` is the length of that child's `dom_child` list.
- **`retention_summary`:**
  - `unreachable_*` counts objects with `pre == u32::MAX` (mirrors excluded);
  - `warnings` includes `"N references point to objects missing from the dump"` when `dangling > 0`, plus the
    index's truncation warning when `index.truncated`.

- [ ] **Step 1: Write failing tests** (unit tests in `mod.rs`, through the public methods):
  - `api_diamond`: `retained_size(A) == Some(sum)`. `dominator_children(None, 0, 10)` has a single row A with
    `child_count == 3`, `kind == Instance` and the right `class_name`.
  - `paging`: ROOT has 5 children. `(None, 1, 2)` returns `rows.len() == 2` and `total == 5`; `(None, 10, 2)`
    returns no rows and `total == 5`.
  - `unknown_and_unreachable`: `retained_size(0xdead) == None` and `retained_size(unreachable) == None`.
    `dominator_children(Some(unreachable), ..)` is `Err`. `retention_summary().unreachable_objects == 1`.
  - `summary_dangling_warning`: one dangling field. The summary has `dangling_refs == 1` and the warning text.
  - `truncated_dump_partial`: cut the builder's bytes mid-instance. Opening works,
    `retention_summary().warnings` is non-empty, and there is no panic.
  - `set_size_model_resets_sizes`: retained(A) under compressed differs from retained(A) after
    `set_size_model(UNCOMPRESSED_64)`.
  - `concurrent_first_use`: share the dump in an `Arc` and call `retained_size(A)` from two threads at once. Both
    give the same `Some`.
  - `empty_dump`: no objects and no roots. `dominator_children(None, 0, 10)` gives `total == 0`, and the summary is
    all zeros.
  - `retained_sizes_batch`: `[A, 0xdead]` gives `[Some(_), None]`, in order.
- [ ] **Step 2:** Run `cargo test -p heap-core retention::tests`. Expected: FAIL to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p heap-core`. Expected: all PASS.
- [ ] **Step 5:** Commit: `feat(heap-core): retention API on HeapDump`.

---

### Task 7: Shortest GC-root paths (`paths.rs`)

**Files:**
- Create: `crates/heap-core/src/retention/paths.rs` (with unit tests).
- Modify: `crates/heap-core/src/retention/mod.rs`. Add the method `retention_paths(&self, id: u64, max_paths:
  usize) -> Result<RetentionPaths>`, which clamps `max_paths` to `1..=10`.

**Interfaces:**
- Consumes: `Graph::{succ, out_degree, is_weak_slot, slot_name, class_name, id_of}` and
  `DomGraph::{pre, vertex, pred_off, pred}`.
- Produces: `pub(crate) fn shortest_paths(g: &Graph, d: &HeapDump, dg: &DomGraph, target: u32, max_paths: usize,
  allow_weak: bool, max_visit: usize, deadline: Instant) -> (Vec<Vec<u32>>, bool /*truncated*/)`. Paths are node
  lists from root to target, and the root node is not included.

**Search** (spec §7):
- **BFS:** a backward BFS from `target` over `pred`, with `HashSet<u32>` visited and a `VecDeque`, keeping a parent
  map for the path tree (`HashMap<u32, u32>`).
- **Weak edges:** when `!allow_weak`, skip predecessor `p` of `c` if every slot `k` of `p` with `succ(p, k) == c` is
  a weak slot.
- **Root hops:** a predecessor equal to `ROOT` (preorder 0) means `c` is a GC root, and that root ends a path.
- **Stopping:** stop when the paths found reach `max_paths` (one per distinct root object), when `max_visit`
  (2,000,000) is reached, or at the `deadline` (200 ms after the call starts, measured after the build).
- **Weak fallback:** `retention_paths` first runs with `allow_weak = false`. If that finds no path and was not
  truncated, it reruns with `true` and sets `weak_only`.
- **Hops:** each `PathHop` gets `field = slot_name(prev, k)` for the first matching `k`, or `None` on the root hop.
- **`root_kind`** on the root hop comes from the first `Index::roots` tag for that id (binary search). The mapping
  is:

| Root sub-record | Label |
|---|---|
| ROOT_JNI_GLOBAL | "JNI global" |
| ROOT_JNI_LOCAL | "JNI local" |
| ROOT_JAVA_FRAME | "thread local" |
| ROOT_NATIVE_STACK | "native stack" |
| ROOT_STICKY_CLASS | "system class" |
| ROOT_THREAD_BLOCK | "thread block" |
| ROOT_MONITOR_USED | "monitor" |
| ROOT_THREAD_OBJECT | "thread" |
| anything else | "GC root" |

- **Unknown or unreachable target:** `Err(Retention("object #<hex> is not reachable from any GC root"))`.

- [ ] **Step 1: Write failing tests:**
  - `static_path_has_field_names`: class `Cache` has static `MAP = m`, `m.table = arr`, `arr[2] = item`, and a
    sticky-class root on `Cache`. The path to `item` has hops `[Cache mirror (root_kind "system class", field None),
    m (field "static MAP"), arr (field "table"), item (field "[2]")]`.
  - `weak_only_when_only_weak`: a JNI-global root on `wr` (a `WeakReference`) and `wr.referent = x`. The result has
    one path and `weak_only == true`.
  - `strong_path_wins`: as above, plus a JNI-global root on `h` with `h.f = x`. The result has `weak_only ==
    false`, and every path avoids the `referent` hop.
  - `several_roots_distinct`: `x` is held by 3 different rooted holders, and `max_paths = 2` gives 2 paths with
    different root objects. Any path is shortest: on a graph with a 2-hop and a 4-hop route from the same root, the
    path has 2 hops.
  - `target_is_root`: `x` is itself a `ROOT_JAVA_FRAME` root, giving one path `[x]` with `root_kind "thread
    local"`.
  - `truncates_on_visit_cap`: call `shortest_paths` with `max_visit = 3` on the chain-of-10 case. It returns
    `truncated == true`.
- [ ] **Step 2:** Run `cargo test -p heap-core retention::paths`. Expected: FAIL to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p heap-core`. Expected: all PASS.
- [ ] **Step 5:** Commit: `feat(heap-core): shortest GC-root paths with field names`.

---

### Task 8: Tauri commands, TS types, `api.ts`, mock, UI tests

**Files:**
- Modify: `apps/desktop/src-tauri/src/lib.rs`. Append three `#[tauri::command]`s after `source_annotations` and
  append them to `generate_handler!`.
- Modify: `apps/desktop/src/ipc/types.ts` and `apps/desktop/src/ipc/api.ts` (appends).
- Modify: `apps/desktop/src/dev/mockIpc.ts`. Add new `case`s before `default`.
- Test: `apps/desktop/src/ipc/retention.test.ts` (new) and `apps/desktop/e2e/retention.spec.ts` (new).
- Modify: `docs/ui/UI-REDESIGN-PROPOSAL.md` §11. Replace the three reserved lines with the refined shapes below,
  noting "refined by sub-project A".

**Interfaces:**
- Consumes: the Task 6 and Task 7 methods.
- Produces the Rust commands, each in the `blocking(move || current(&state)…)` style the existing commands use,
  with errors mapped via `to_string()`:
  - `dominators(parent: Option<u64>, offset: usize, limit: usize) -> Cmd<DominatorPage>`;
  - `retained_sizes(ids: Vec<u64>) -> Cmd<Vec<RetainedSize>>`, which returns `Err("Too many objects requested at
    once.")` when `ids.len() > 500`;
  - `retention_paths(object_id: u64, max_paths: usize) -> Cmd<RetentionPaths>`.
- Produces the TS types (appended to `types.ts`):

```ts
export interface DominatorRow { id: number; class_name: string; kind: ObjectSummary["kind"]; shallow_bytes: number; retained_bytes: number; child_count: number }
export interface DominatorPage { rows: DominatorRow[]; total: number }
export interface RetainedSize { id: number; retained_bytes: number | null }
export interface PathHop { object: number; class_name: string; field: string | null; root_kind: string | null }
export interface RetentionPaths { paths: PathHop[][]; weak_only: boolean; truncated: boolean }
```

- Produces the `api.ts` entries: `dominators(parent: number | null, offset: number, limit: number)`,
  `retainedSizes(ids: number[])` and `retentionPaths(objectId: number, maxPaths: number)`. Their invoke argument
  names are `{ parent, offset, limit }`, `{ ids }` and `{ objectId, maxPaths }`; Tauri maps camelCase to snake_case.
- **Mock data:**
  - a fixed tree: root children `[ArchiveDownloader 0x7f0100 (retained 536_900_000, child_count 1),
    java.lang.Class 0x100 (retained 4_096, 0)]`; under `0x7f0100`, `byte[] 0x7f01b8 (536_870_912, 0)`;
  - `retained_sizes` returns these values, or `null` for unknown ids;
  - `retention_paths(0x7f01b8)` returns one strong path: thread `download-worker-3` (`root_kind "thread local"`) →
    `ArchiveDownloader.buffer` → `byte[]`;
  - any other id returns `{ paths: [[weak hop…]], weak_only: true, truncated: false }`;
  - `mode === "fail"` throws `"disk on fire"`.

- [ ] **Step 1: Write failing tests:**
  - vitest `retention.test.ts`:
    - spy `invoke` and check that `api.retentionPaths(5, 3)` invokes `"retention_paths"` with `{ objectId: 5,
      maxPaths: 3 }`;
    - check that `api.dominators(null, 0, 50)` sends `{ parent: null, offset: 0, limit: 50 }`.
  - e2e `retention.spec.ts`: after `page.goto("/")`, call the commands through
    `window.__TAURI_INTERNALS__.invoke` and assert that:
    - `dominators` returns 2 root rows;
    - `retention_paths` for `0x7f01b8` has `weak_only false` and its last hop `class_name "byte[]"`.
- [ ] **Step 2:** Run `cd apps/desktop && pnpm test -- retention && pnpm e2e retention`. Expected: FAIL.
- [ ] **Step 3:** Implement the commands, types, `api.ts` entries, mock cases and the §11 doc update.
- [ ] **Step 4:** Run `cd apps/desktop && pnpm build && pnpm test && pnpm e2e`, then `cargo build -p
  heap-analyzer-desktop`. Use the src-tauri crate's real package name from its `Cargo.toml`; this is a debug check
  build only. Expected: all PASS.
- [ ] **Step 5:** Commit: `feat(desktop): dominators, retained_sizes, retention_paths IPC`.

---

### Task 9: Benchmark, gates, PR

**Files:**
- Modify: `crates/heap-core/src/retention/dominators.rs`. Add `#[test] #[ignore] fn bench_5m_objects()`: it builds a
  5,000,000-object dump in memory with the `DumpBuilder` (a branching tree of 3 children per node, plus 10 % random
  cross edges, seeded), then times `HeapDump::open` + `build_retention`. It prints the time in ms and asserts ≤
  12.5 s (2.5 s per million) when `cfg!(not(debug_assertions))`.

- [ ] **Step 1:** Run `cargo test -p heap-core --release bench_5m_objects -- --ignored --nocapture`. Record the
  time. If it is over 12.5 s, parallelise phase 2's counting pass with `rayon` (allowed by spec §9) and rerun.
- [ ] **Step 2:** Run every Global Constraints gate. Expected: every gate passes. Fix anything that fails.
- [ ] **Step 3:** Commit any fixes. Run `git fetch origin && git rebase origin/main` and rerun the gates if `main`
  moved.
- [ ] **Step 4:** Push the branch and open a PR to `main` with `gh pr create`. The body:
  - summarises the API;
  - lists the contract refinements from spec §6 ("tell the founder");
  - notes the disk need (~45 B/object) for H;
  - reports the benchmark number.
- [ ] **Step 5:** Append the PR link to the shared note `A-retention-notes.md`.
