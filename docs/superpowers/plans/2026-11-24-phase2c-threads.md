# Phase 2c — Threads Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Memory per thread, values per frame and who-blocks-whom in the engine, shown in the Threads view and as findings.

**Architecture:** The retention graph links each thread's `JAVA_FRAME` locals under its thread object, so a thread's retained size is its memory and the 2b suspect detector sees threads. A new `blocking` module reads `parkBlocker` / `exclusiveOwnerThread` / `runner` into wait records and owner cycles; two new detectors turn them into findings. The Threads view and MCP read the new overview fields.

**Tech Stack:** Rust 2024 (heap-core, heapai), React/TypeScript (apps/desktop), vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-11-24-phase2c-threads-design.md`

## Global Constraints

- Never use, port or open anything under `tools/`, `testing/fixes/`, `testing/work/`. Field names come from public JDK layouts: `parkBlocker`, `exclusiveOwnerThread`, `runner`, `carrierThread`.
- Every read bounds-checked; missing fields or odd classes give no wait info, never an error or panic.
- No new dependencies.
- Titles never contain thread names or String values; heap text is never rendered as HTML (UI goes through `visibleText`); class names to MCP/AI are labelled untrusted.
- `DETECTOR_VERSION` becomes 3.
- Thresholds: contention needs ≥ 3 waiters on one blocker owned by one thread.
- Run scripts with `bash "<script>"`; use `pnpm.cmd`; don't run vitest alongside cargo.

## Review Focus

1. A local that is also a JNI-global/sticky root: it must stay a root (still reachable, retained not double-counted). → Task 1 `local_with_other_root_stays_a_root`.
2. A thread object id with no instance in the dump (truncated dump): its locals stay roots; no panic. → Task 1 `unknown_thread_keeps_locals_as_roots`.
3. A parked thread whose `parkBlocker` is a lock with a null owner (latch/semaphore/read lock): wait shown, no owner, never in a deadlock. → Task 3 `latch_has_no_owner`.
4. A self-cycle (thread owns the lock it waits on — corrupted or reentrant edge): reported as no deadlock unless ≥ 2 distinct threads; no infinite loop. → Task 3 `self_wait_is_not_a_deadlock`.
5. Retention not built yet when the Threads view loads: Memory shows "—" and fills in after findings load without a reload. → Task 6 `ThreadsView fills memory after findings load`.

---

### Task 1: Threads own their locals in the retention graph

**Files:**
- Modify: `crates/heap-core/src/retention/graph.rs` (`Graph::new`, `out_degree`, `slot_raw`, `slot_name`)
- Test: `crates/heap-core/src/retention/mod.rs` tests module (uses `testdump::DumpBuilder`)

**Interfaces:**
- Produces: `Graph` field `locals: Vec<(u32, Box<[u64]>)>` sorted by thread node (private); local slots come after the thread's field slots; `slot_name` of a local slot is `"<local>"`. Public behaviour: `retained_size(thread_obj)` includes local-only objects; `holder_field(thread, local) == Ok(Some("<local>".into()))`.

- [ ] **Step 1: Write the failing tests** in `retention/mod.rs` tests:
  - `thread_retains_its_locals`: thread T (serial 1) with frames f0,f1; local A (64-byte prim array) in f0 only; object S (instance) held by both f0 and f1. After `build_retention`, `retained_size(T)` ≥ shallow(T)+shallow(A)+shallow(S); `immediate_dominator(S) == Some(T)`.
  - `local_with_other_root_stays_a_root`: local L also `ROOT_JNI_GLOBAL`. `immediate_dominator(L)` is None (root child) and `retained_size(T)` excludes L.
  - `unknown_thread_keeps_locals_as_roots`: `ROOT_THREAD_OBJECT` naming an id with no instance; its local X is still reachable (`retained_size(X)` is `Some`).
  - `local_path_goes_through_thread`: `retention_paths(A, 1)` hops are `[T, A]`, A's hop field `"<local>"`, root kind is the thread-object kind string `paths::root_kind` returns for T.
  - `holder_field_names_a_local`: `holder_field(T, A) == Some("<local>")`.
- [ ] **Step 2: Run** `cargo test -p heap-core retention::` — Expected: the 5 new tests FAIL (A/S dominated by root, path starts at A).
- [ ] **Step 3: Implement** in `Graph::new`: map thread serial → thread object id from `ix.thread_roots`; for each `java_frame_roots` entry whose thread object resolves via `node_of_id`, push the local id into that thread's list (sort + dedup per thread). Remove from `roots` only ids whose every root record is `ROOT_JAVA_FRAME` with a resolved thread (check `ix.roots` kinds `(id, sub_tag)`). Extend `out_degree` (Instance arm adds the thread's local count), `slot_raw` (k past fields → local), `slot_name` (→ `"<local>"`). Look the thread up with `binary_search_by_key` on node.
- [ ] **Step 4: Run** `cargo test -p heap-core` — Expected: all pass (fix any 2a/2b test whose numbers legitimately changed only with a ledgered ruling naming the test).
- [ ] **Step 5: Commit** `feat(retention): a thread owns its stack locals`.

### Task 2: Values per frame and memory per thread

**Files:**
- Modify: `crates/heap-core/src/threads.rs` (`LocalRef`, `ThreadOverview`, `local_ref`, `overview_of`)
- Modify: every struct literal of `LocalRef` / `ThreadOverview` (`crates/ai-core/src/pack.rs:652`, tests, `crates/heap-core/tests/synthetic.rs:602`)
- Test: `crates/heap-core/src/threads.rs` tests (DumpBuilder via `crate::retention::testdump`)

**Interfaces:**
- Consumes: Task 1 retention behaviour.
- Produces: `LocalRef.retained_bytes: Option<u64>`; `LocalRef.largest_reachable: Option<LargestReachable>` filled; `ThreadOverview.retained_bytes: Option<u64>`. All `None` while `!retention_ready()`.

- [ ] **Step 1: Failing tests**:
  - `locals_show_retained_and_largest_child`: local H (instance with field `items` → `Object[]` of 3 × 100-byte arrays). After `build_retention`, `thread_stack(1)` local H: `retained_bytes == retained_size(H)`, `largest_reachable == Some({via_field: "items", class_name: "java.lang.Object[]", bytes: retained(arr), length: Some(3)})`.
  - `nothing_before_retention`: same dump, no build: `retained_bytes` and `largest_reachable` are None, overview `retained_bytes` None.
  - `overview_has_thread_memory`: overview row for serial 1 has `retained_bytes == retained_size(T)`.
- [ ] **Step 2: Run** `cargo test -p heap-core threads::` — Expected: compile FAIL (no field).
- [ ] **Step 3: Implement**: largest child = first of `dominator_children(Some(id), 1)`; `via_field` = `holder_field(id, child)` or `""`; `length` = element count for arrays, else None. Only when `retention_ready()`. Update struct literals elsewhere with `None`.
- [ ] **Step 4: Run** `cargo test --workspace` — Expected: pass.
- [ ] **Step 5: Commit** `feat(threads): retained size per local and per thread`.

### Task 3: Who blocks whom

**Files:**
- Create: `crates/heap-core/src/blocking.rs` (+ `mod blocking; pub use blocking::{Wait, WaitKind};` in `lib.rs`)
- Modify: `crates/heap-core/src/threads.rs` (`ThreadOverview` gains `waiting_on`, `waiters`, `deadlocked`)
- Modify: `crates/heap-core/src/retention/testdump.rs` only if a helper is needed for class hierarchies with named fields (it already supports `class` with supers/fields)
- Test: `crates/heap-core/src/blocking.rs` tests

**Interfaces:**
- Produces:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)] #[serde(rename_all = "lowercase")]
  pub enum WaitKind { Lock, Future, Condition, Other }
  #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
  pub struct Wait {
      pub kind: WaitKind,
      pub blocker_id: u64,
      pub blocker_class: String,   // raw
      pub lock_name: String,       // display: enclosing class for $Sync/$FairSync/$NonfairSync, else simple raw
      pub owner_serial: Option<u32>,
      pub owner_object: Option<u64>,
  }
  pub struct Waits { pub by_thread: BTreeMap<u64, Wait>, pub cycles: Vec<Vec<u64>> } // key: waiting thread object id
  impl HeapDump { pub fn waits(&self) -> &Waits }   // OnceLock-cached like threads()
  ```
  `ThreadOverview` new fields: `waiting_on: Option<Wait>`, `waiters: u32`, `deadlocked: bool`.
- Waiting threads = `thread_roots` objects (state Parked/Waiting/TimedWaiting or unknown) plus every `java.lang.VirtualThread` instance; field read with `thread_field`-style lookup of `parkBlocker` on `java.lang.Thread`.
- Owner rules exactly as spec §4.3 (walk supers for `java.util.concurrent.locks.AbstractOwnableSynchronizer`; `…AbstractQueuedSynchronizer$ConditionObject` / `…AbstractQueuedLongSynchronizer$ConditionObject` → Condition; `java.util.concurrent.FutureTask` → Future via `runner`). Owner serial via `thread_roots` object ids, and for a virtual-thread owner via the carrier map (expose `mounted` from `compute_threads` as a `pub(crate)` cached map if needed).
- Cycles: follow `owner_object` links (Lock and Future only); a cycle needs ≥ 2 distinct threads; each reported once, rotated to start at its smallest object id; walks bounded by thread count.

- [ ] **Step 1: Failing tests** (build JDK-shaped classes with DumpBuilder: `java.lang.Thread{parkBlocker, threadStatus}`, `AbstractOwnableSynchronizer{exclusiveOwnerThread}`, `AbstractQueuedSynchronizer` super, `java.util.concurrent.locks.ReentrantLock$NonfairSync`, `CountDownLatch$Sync`, `FutureTask{runner}`):
  - `two_thread_deadlock`: T1 waits on L2 owned by T2, T2 waits on L1 owned by T1 → `cycles == [[min(T1,T2), other]]`, both `deadlocked`, `lock_name == "ReentrantLock"`.
  - `latch_has_no_owner`: T waits on a CountDownLatch$Sync with null owner → kind Lock, owner None, no cycle, `lock_name == "CountDownLatch"`.
  - `future_owner_is_runner`: T1 waits on FutureTask whose runner is T2 → kind Future, `owner_serial == Some(2)`.
  - `condition_has_no_owner`: blocker class `…AbstractQueuedSynchronizer$ConditionObject` → kind Condition, owner None.
  - `self_wait_is_not_a_deadlock`: T waits on a lock it owns → no cycle.
  - `waiters_counted`: 3 threads wait on L owned by T0 → T0's overview `waiters == 3`.
  - `unmounted_virtual_thread_waits`: a VirtualThread instance (no thread root) parked on L owned by T1, and T1 parked on L' owned by that virtual thread → one cycle containing the VirtualThread id.
  - `runnable_thread_ignored`: threadStatus RUNNABLE with a stale parkBlocker → no wait.
- [ ] **Step 2: Run** `cargo test -p heap-core blocking::` — Expected: compile FAIL.
- [ ] **Step 3: Implement** `blocking.rs` and the overview fields.
- [ ] **Step 4: Run** `cargo test --workspace` — Expected: pass.
- [ ] **Step 5: Commit** `feat(threads): who blocks whom and deadlock cycles`.

### Task 4: Findings — deadlock, lock contention, thread suspects

**Files:**
- Create: `crates/heap-core/src/detect/locks.rs` (`pub(super) fn deadlock(ctx) -> Result<Vec<Finding>, Stop>`, `pub(super) fn contention(ctx) -> …`)
- Modify: `crates/heap-core/src/detect/rules.rs` (`ALL` gains `("deadlock", super::locks::deadlock)`, `("lock-contention", super::locks::contention)` before `suspect`); `finding()` made `pub(super)`
- Modify: `crates/heap-core/src/detect/mod.rs` (`DETECTOR_VERSION = 3`; `WHY_HIGH_DEADLOCK`; the Low loop skips findings whose detector is `deadlock` or `lock-contention`; merge: neither is a merge target)
- Modify: `crates/heap-core/src/detect/fixes.rs` (`DEADLOCK`, `CONTENTION`)
- Modify: `crates/heap-core/src/detect/suspects.rs` (thread wording)
- Test: `crates/heap-core/src/detect/tests.rs`

**Interfaces:**
- Consumes: `HeapDump::waits()` (Task 3), Task 1 graph.
- Copy (exact):
  - `WHY_HIGH_DEADLOCK = "The dump records who holds each lock or runs each task, and they wait on each other."`
  - deadlock id `deadlock:{n}` (n from 1, cycles in `waits().cycles` order), Critical, High; title_plain `"{k} threads are deadlocked, each waiting for the next ({names})"` where names = distinct `lock_name`s joined by ", "; title_expert adds raw blocker classes. Evidence: Object(each thread object) then Object(each blocker). retained_bytes = sum of the threads' retained (0 without retention).
  - contention id `lock-contention:{lock_name}` then `#2`, `#3` by waiter count desc; High, Medium/WHY_RULE; title_plain `"{n} threads wait on a {lock_name} held by one thread"`. Evidence: Object(owner thread), Object(blocker), Count{label:"waiting threads", n}. Threads in a deadlock cycle don't count toward contention groups that are the cycle itself (a group whose owner is in a cycle still counts other waiters).
  - Suspect: when the candidate's class is `java.lang.Thread` or a subclass (walk supers; include `java.lang.VirtualThread`), title_plain starts `"One thread keeps {size} alive"`; when `holder_field` is `"<local>"`, the "piles up in" part reads `"in a local variable of {Class}.{method}"` using the topmost frame of that thread whose locals contain the accumulation point (simple class name), and no Field citation is added.
- [ ] **Step 1: Failing tests**:
  - `deadlock_finding_is_critical_and_high` (reuse Task 3 dump shape via a helper in tests.rs): id `"deadlock:1"` (`finding()` prefixes the detector, so pass `"1"`). Assert severity Critical, confidence High, why == WHY_HIGH_DEADLOCK, title contains "2 threads are deadlocked" and "ReentrantLock", no thread name text in either title.
  - `deadlock_stays_high_without_retention`: `run_with(..., Err(..))` → still High.
  - `contention_needs_three`: 2 waiters → none; 3 → one finding `lock-contention:ReentrantLock` with Count 3.
  - `two_contended_locks_get_numbered_ids`: two owners, 4 and 3 waiters on same lock class → ids `lock-contention:ReentrantLock` and `lock-contention:ReentrantLock#2` (4-waiter group first).
  - `thread_suspect_names_a_local`: thread with a local `Object[]` of 1000 × 1 KB arrays (≥ 10 % of heap) in frame `com.a.Export.run` → a `suspect` finding whose title_plain starts "One thread keeps" and contains "in a local variable of Export.run", no Field citation.
  - `crash_site_merges_into_thread_suspect`: if the crash-site rule cites the local array (OOM frame on that thread), the report has one finding (rule id kept) with confidence High.
- [ ] **Step 2: Run** `cargo test -p heap-core detect::` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — Expected: pass (update report tests that print `version 2` via `DETECTOR_VERSION`, nothing hard-coded).
- [ ] **Step 5: Commit** `feat(detect): deadlock, lock contention and thread suspects`.

### Task 5: MCP and export consumers

**Files:**
- Modify: `crates/heapai/src/mcp.rs` (`get_threads` / `thread_out`: add `retained_bytes`, `waiting_on {kind, lock_name_untrusted, owner_thread_serial}`, `waiters`, `deadlocked`; `clean_finding` needs no change — evidence kinds are existing ones)
- Modify: `crates/heapai/src/report.rs` if its thread table prints overview rows (add a Memory column)
- Test: existing mcp/report tests

**Interfaces:** consumes Task 2–3 overview fields. Ruling already made in planning: the AI pack has no thread overview section (it only maps serials to names), so the AI sees phase 2c through findings only; no `pack.rs` change beyond Task 2's struct literal.

- [ ] **Step 1: Failing test** `get_threads_reports_memory_and_waits` in mcp tests (in-memory dump with a deadlock): JSON thread entries carry `retained_bytes`, `waiting_on.lock_name_untrusted == "ReentrantLock"`, `deadlocked == true`.
- [ ] **Step 2: Run** `cargo test -p heapai` — Expected: FAIL.
- [ ] **Step 3: Implement** (class names through the same `clean(.., ANY)` used for frames).
- [ ] **Step 4: Run** `cargo test --workspace` — Expected: pass.
- [ ] **Step 5: Commit** `feat(mcp): thread memory and waits in get_threads`.

### Task 6: Threads view and locals table

**Files:**
- Modify: `apps/desktop/src/ipc/types.ts` (`Wait`, `WaitKind`, `ThreadOverview` + `LocalRef` fields)
- Modify: `apps/desktop/src/ipc/queries.ts` (invalidate `threadsKey(dump)` and thread-stack keys when the findings query succeeds)
- Modify: `apps/desktop/src/features/threads/ThreadRow.tsx`, `ThreadList.tsx`, `rows.ts`, `LocalsTable.tsx`, `threads.css`
- Modify: `apps/desktop/src/dev/mockIpc.ts`, `dev/worst.ts` (deadlock between 2 threads, 3 waiters on one lock, retained sizes; the two new findings)
- Test: `ThreadRow.test.tsx`, `LocalsTable.test.tsx`, `rows.test.ts`, `e2e/threads.spec.ts`, `e2e/findings.spec.ts` (counts)

**Interfaces:** consumes the JSON of Tasks 2–4. Copy (exact):
- Row meta gains `· {human bytes} kept alive` when `retained_bytes != null`, else nothing.
- Wait line (`data-testid="thread-wait"`), under the summary in the open body and as the row's title attribute: Lock with owner → `Waiting for a {lock_name} held by {owner name}`; Lock without → `Waiting for a {lock_name} (owner not recorded)`; Future → `Waiting for a FutureTask run by {owner name}` / `Waiting for a FutureTask (runner not recorded)`; Condition → `Waiting for a signal on a condition`; Other → `Waiting on a {lock_name}`. Owner name is a button that selects/opens that thread's row. Owner not in the list → `an unlisted thread`.
- `waiters > 0` → `{n} thread(s) wait on this thread`.
- `deadlocked` → a text badge `Deadlock` (`data-testid="thread-deadlock"`).
- Bar gains a sort select `Order: Activity | Memory` (`aria-label="Sort threads"`); Memory sorts groups by the rep's `retained_bytes` desc, nulls last.
- Locals table gains a `Kept alive` column: `{human(retained)}` and, when `largest_reachable`, a second line `{human(bytes)} in {via_field || "a child"} ({simple class})`; "—" when null. All heap text through `visibleText`.

Plan-time ruling: the Threads view is a list of grouped rows, not a table, so "sortable Memory column" (spec §4.5) is a figure in each row plus a sort control.

- [ ] **Step 1: Failing vitest tests**: ThreadRow shows the wait line text for each kind (4 cases) and the Deadlock badge; owner button calls `onSelectThread(serial)`; LocalsTable shows "Kept alive" values and "—"; rows.ts memory sort puts nulls last; `ThreadsView fills memory after findings load` (mock api: overview first without retained, after findings resolve the query refetches with retained).
- [ ] **Step 2: Run** `cd apps/desktop && pnpm.cmd vitest run src/features/threads` — Expected: FAIL.
- [ ] **Step 3: Implement**, mock data included (one deadlock pair, one owner with 3 waiters; one wait-on owner name containing `<img src=x onerror=alert(1)>` to prove escaping).
- [ ] **Step 4: Run** `pnpm.cmd vitest run` then `pnpm.cmd build` — Expected: pass.
- [ ] **Step 5: e2e**: in `threads.spec.ts` add `deadlocked threads are marked and link to their owner` (badge visible, clicking owner opens the other row, no `img` element injected, axe clean); update `findings.spec.ts` / `ai.spec.ts` counts for the two new mock findings. Run `pnpm.cmd playwright test` — Expected: all pass.
- [ ] **Step 6: Commit** `feat(ui): thread memory, waits and deadlocks in the Threads view`.
