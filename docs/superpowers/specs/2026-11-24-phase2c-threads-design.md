# Phase 2c — memory per thread, values per frame, who blocks whom

Status: draft for approval · 2026-11-24 · builds on phase 2b (#44)

## 1. Intent

On a real 2.8 GB dump it was hard to trace the main thread and the other threads: the Threads view shows
stacks and locals, but not how much each thread keeps alive, what each local really holds, or which thread
is waiting for which. Phase 2c answers those three questions in the engine and shows them in the Threads view
**and** as findings (user's ruling), so the AI, the export and MCP see the same list.

## 2. Goals, non-goals, anti-goals

Goals
- **Memory per thread:** one retained size per thread, counted the way Eclipse MAT counts it (a thread owns its
  stack locals).
- **Values per frame:** each local shows its retained size and the biggest thing it keeps alive.
- **Who blocks whom:** for each parked thread, what it waits on and, when the dump records it, which thread holds it.
- **Findings:** a Critical deadlock finding; a contention finding when 3 or more threads wait on one owner; thread
  memory suspects via the phase 2b suspect detector with no new detector code.

Non-goals
- `synchronized` monitors: HPROF does not record monitor owners. A BLOCKED thread is shown as blocked, with no owner.
- Read-lock holders of `ReentrantReadWriteLock` (not recorded per thread).
- New views or tabs. The Threads view gains a column and a line.
- MAT comparison (phase 3).

Anti-goals (a failure even if it works)
- Naming an owner the dump does not prove (guessing from stack frames).
- A "deadlock" that is not a closed cycle of owner links.
- Thread names (heap text) in finding titles, or rendered as HTML anywhere.
- Opening a 2.8 GB dump becoming noticeably slower.

## 3. Approaches (decided)

1. **A thread owns its locals (chosen).** In the retention graph, each `JAVA_FRAME` local becomes an outgoing
   reference of its thread object instead of a GC root of its own. A thread's memory is then its retained size.
   Shared objects across frames of one thread are counted; threads become dominator-tree candidates, so the 2b
   suspect detector finds them; phase 3 compares like with like.
   Cost: retained sizes change for anything held only by stack frames. Retention is rebuilt each session (temp
   scratch), so no cache migration; `DETECTOR_VERSION` becomes 3 because findings change.
2. Sum the locals' retained sizes afterwards. Nothing else changes, but anything two frames share counts for no
   thread, so the number is low exactly when a thread builds a big structure across calls, and it would disagree
   with MAT.

Who blocks whom has one sensible way (§4.3). Each thread waits on at most one owner, so deadlock detection is
following owner links until one returns to its start; Tarjan SCC is not needed.

## 4. Design

### 4.1 Retention graph: threads own their locals

In `retention/graph.rs`:
- Build, per thread object node, the sorted, deduplicated list of its locals from `java_frame_roots`
  (`(object id, thread serial, frame number)`), joining thread serial → `thread_roots[].object_id`.
- A local moves from the root list to its thread **only** when its thread object is a known node. Locals whose
  thread is unknown stay roots, as today.
- An object that is also a root of another kind (JNI global, sticky class, …) stays in the root list too; it is
  simply also a successor of its thread. (The virtual root then dominates it, as today.)
- The thread node's out-degree grows by its local count; the extra slots come after its field slots. `slot_raw`
  returns the local id; `slot_name` returns `"<local>"`. `weak_slot` is unchanged (locals are strong).
- A local held by two threads is a successor of both; the dominator tree places it under the root, which is right.
- *(My call, builder check)* A mounted virtual thread's frames are dumped on its carrier's stack, so its locals go
  to the carrier thread object — the same row the Threads view shows ("carrier (carrying virtual thread …)"). Tested.

Consequences that must hold, with tests:
- Retained size of a thread object = its own fields' subtree + objects held only by its locals, including
  objects shared by two of its frames.
- `retention_paths` to a local-only object read `root (thread object) → Thread → <local> → …`, root kind
  `thread object`.
- `holder_field(thread, local)` returns `Some("<local>")`; titles and route lines say "a local variable" for it
  (see 4.4).

### 4.2 Values per frame

`LocalRef` gains `retained_bytes: Option<u64>` (None while retention isn't built). `largest_reachable` (already in
the type, always None today) is filled: the local's largest dominator child — `via_field` from `holder_field`
(empty string when the child is not a direct field), its class, its retained bytes, and `length` for arrays.
`ThreadOverview` gains `retained_bytes: Option<u64>`.

Retention is built lazily (first findings call). The thread overview and stacks report `None` before that;
the UI refetches threads once findings have loaded (they share a query invalidation), so the Memory column fills in
without a reload.

### 4.3 Who blocks whom

New `threads::blocking` logic in heap-core, computed with the overview:
- For each thread whose state is Parked / Waiting / TimedWaiting (or unknown), read `Thread.parkBlocker`.
  Non-null → a `Wait` record:
  ```rust
  pub struct Wait {
      pub kind: WaitKind,           // Lock, Future, Condition, Other
      pub blocker_id: u64,
      pub blocker_class: String,
      pub owner_serial: Option<u32>,  // a thread in this dump
      pub owner_object: Option<u64>,  // the owner thread object, even if unlisted
  }
  ```
- Owner rules (fields read with `declared_field`, class hierarchy walked):
  - the blocker extends `java.util.concurrent.locks.AbstractOwnableSynchronizer` → owner
    `exclusiveOwnerThread` (null for latches, semaphores and read locks → no owner, kind `Lock` still).
  - `AbstractQueuedSynchronizer$ConditionObject` (or `…LongSynchronizer$ConditionObject`) → kind `Condition`, no
    owner (waiting for a signal, not a holder).
  - `java.util.concurrent.FutureTask` → kind `Future`, owner `runner`.
  - anything else → kind `Other`, no owner.
- Owner object → serial by matching `thread_roots[].object_id`; also through the JDK 21 carrier ↔ virtual thread
  map the engine already builds. No match → `owner_serial: None`, `owner_object` kept.
- *(My call, builder check)* **Virtual threads count.** Waits are keyed by thread **object id**, not serial. Besides
  the listed threads, every `java.lang.VirtualThread` instance (the engine already scans them for the carrier map)
  is read for `parkBlocker`, so unmounted virtual threads count as waiters and as deadlock links. They appear in
  findings as Object citations; the Threads view lists only its usual rows and counts them in "n threads wait on
  this thread".
- *(My call, builder check)* **Lock names:** the `parkBlocker` of a `ReentrantLock` is its Sync
  (`ReentrantLock$NonfairSync`). Titles, ids and the Threads view use the enclosing class when the blocker class is
  a nested `…$Sync` / `…$FairSync` / `…$NonfairSync` (so "ReentrantLock", "ReentrantReadWriteLock"); `blocker_class`
  in `Wait` keeps the raw name.
- `ThreadOverview` gains `waiting_on: Option<Wait>` and `waiters: u32` (how many threads wait on something this
  thread owns).

Deadlock: follow owner links (thread object → owner thread object) from each thread; *(my call)* both `Lock` and
`Future` links count, since a thread waiting for a task that waits for its lock is just as stuck; a link that returns to a thread already on the current
walk closes a cycle. Each cycle is reported once (by its smallest serial). A thread waiting on a deadlocked thread
is not itself in the cycle.

### 4.4 Findings

Two new rules in `detect/rules.rs` (detector ids `deadlock`, `lock-contention`), plus wording changes in the 2b
suspect detector:

- **Deadlock** — id `deadlock:{n}` (n = cycle number, smallest serial first). Severity Critical, confidence High
  ("The dump records who holds each lock or runs each task, and they wait on each other."). Title: "{k} threads are
  deadlocked, each waiting for the next ({lock or task class simple names})". Evidence: Object(each thread object), Object(each blocker). Fix: new
  `fixes::DEADLOCK` (take locks in one fixed order, or use `tryLock` with a timeout).
- **Lock contention** — *(my call)* when ≥ 3 threads wait on **one blocker** owned by one thread (grouped by
  (owner object, blocker object)). Id `lock-contention:{blocker class}`, repeats get `#2`, `#3`… largest group first,
  like 2b's suspects, so `run_with` never drops one. Severity High, confidence Medium (WHY_RULE). Title:
  "{n} threads wait on a {blocker class} held by one thread". Evidence: Object(owner thread), Object(blocker),
  Count("waiting threads", n). Fix: `fixes::CONTENTION` (shorten the critical section, look at what the owner is
  doing — its stack is in the Threads view).
- **Thread memory suspects** come from the 2b detector: a thread object now is a virtual-root child, so it is a
  candidate when it holds ≥ 10 %. Wording: when the candidate is a `java.lang.Thread` (or subclass), the title
  starts "One thread keeps {size} alive"; when the holder field is `<local>`, it says "in a local variable of
  {Class}.{method}" (the topmost frame holding that local) instead of a field name, and no Field citation is added.
- Titles never contain thread names; the UI shows names from the Object citations, through `visibleText`.
- Merging follows 2b: the crash-site rule or the ThreadLocal rule citing objects under a thread suspect's
  accumulation point fold into one finding.
- Both new rules need no retention; with retention unavailable they keep their own confidence (the Low rule in
  `run_with` applies only to size-based findings — this is the one change to that rule).

### 4.5 Where it shows

- **Threads view:** a sortable Memory column (retained, "—" until ready). Under a waiting thread's summary, one
  line: "Waiting for {blocker simple class} held by {owner name}" / "… (owner not recorded)" / "Waiting for a
  FutureTask run by {name}" / "Waiting for a signal on a condition". A thread others wait on shows "{n} threads
  wait on this thread". Owner names are links that select that thread. Deadlocked threads get a "Deadlock" badge
  (text, not colour only).
- **Locals table:** Retained column and a "keeps alive" cell: "{bytes} in {via_field} ({class})".
- **Findings / export / AI / MCP:** the new findings flow as they are. `get_threads` and the AI pack's thread
  section carry `retained_bytes`, `waiting_on` (class names labelled untrusted) and `waiters`.
- Mock IPC gets a deadlock between two threads, one contended lock with 3 waiters, and retained sizes.

## 5. Constraints

- Own engine; nothing under `tools/`. Field names are from the public JDK sources' layouts (`parkBlocker`,
  `exclusiveOwnerThread`, `runner`).
- Every read bounds-checked; a dump with missing fields or odd classes yields no wait info, never an error.
- No new dependencies.
- Heap text stays labelled untrusted and never rendered as HTML.

## 6. Left to the builder

- Exact Rust layout of the per-thread locals list in `Graph` (sorted vec of (thread node, locals) is enough).
- How the UI shares the refetch between findings and threads.
- Test dumps via `DumpBuilder`: two frames sharing one object; a local also held by a JNI global; a two-thread
  ReentrantLock deadlock; a latch with no owner; a FutureTask; 3 waiters on one lock; a thread-suspect with a big
  local array.
