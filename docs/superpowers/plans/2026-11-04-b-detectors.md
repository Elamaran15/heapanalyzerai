# B detectors Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `HeapDump::findings()` with the 8 MVP detectors, isolation, severity and our own fix guidance, plus the `findings` IPC command and TS types.

**Architecture:** New `crates/heap-core/src/detect/` module: `mod.rs` (types, runner, severity, cache), `rules.rs` (detectors), `fixes.rs` (static guidance). Detectors run in-crate on top of the retention graph (`Graph`, `DomGraph`, `Sizes`) and the index.

**Tech Stack:** Rust 2024 (std only, no new deps), Tauri 2, TypeScript, vitest.

**Spec:** `docs/superpowers/specs/2026-11-04-b-detectors-design.md`

## Global Constraints

- "Large" = retained ≥ max(1 MiB, 1 % of reachable bytes).
- Severity: ≥ 30 % critical, ≥ 10 % high, ≥ 1 % medium, else low; waste low, medium at ≥ 10 %.
- Titles never contain String values or thread names.
- No panics escape `findings()`; per-detector deadline 30 s.
- Shared lists (`heap-core/src/lib.rs`, `src-tauri/src/lib.rs`, `api.ts`, `types.ts`, `mockIpc.ts`): append only.

## Review Focus

- Dump with no retention (graph build fails): retention detectors report `failed`, count detectors still produce findings.
- Damaged dump (bad array/field offsets): every read goes through bounds-checked `Reader`/`fields`, never panics.
- Huge heaps: string hashing is O(string bytes), and every loop calls `ctx.check()`.
- Same object found by two detectors: allowed (different detectors), but one detector never emits two findings with the same `id`.
- Size model change: `set_size_model` resets the findings cache.

---

### Task 1: Framework + crash-site

**Files:** Create `crates/heap-core/src/detect/{mod.rs,fixes.rs,rules.rs}`; modify `crates/heap-core/src/lib.rs` (append `pub mod detect;`, `pub use`, cache field, reset).

**Produces:** `Finding`, `Citation`, `FixGuidance`, `Severity`, `FindingReport`, `DetectorRun`, `RunStatus`; `HeapDump::findings(&self) -> &FindingReport`; `pub(crate) fn run_detectors(d, &[(&'static str, DetectorFn)], budget: Duration) -> FindingReport`; `Ctx { d, deadline, large, reachable }` with `check()` and `retention()`.

- [ ] Tests: `panicking_detector_is_isolated`, `timed_out_detector_is_isolated` (zero budget), `crash_site_finding` (dump with an `OutOfMemoryError.<init>` frame is not buildable with DumpBuilder → test via a stack-free dump: no crash finding, `runs` lists every detector `ok`).
- [ ] Implement, run `cargo test -p heap-core detect`, commit.

### Task 2: Retention detectors

`full-buffering` (BAOS / ResultSet branch), `captured-outer`, `static-collection`, `thread-local` in `rules.rs`.

- [ ] Tests (positive + negative each): static HashMap holding a 2 MiB byte[] → one high/critical `static-collection`; same array held by a non-collection static → none. Inner class with `this$0` dominating a 2 MiB outer → `captured-outer`. `ByteArrayOutputStream` with 2 MiB `buf` → `full-buffering`. Thread with `threadLocals` → map → table → entry `value` 2 MiB → `thread-local`.
- [ ] Implement, test, commit.

### Task 3: Count detectors

`per-key-duplication`, `client-churn`, `engine-waste` (duplicate strings, empty collections, boxed primitives).

- [ ] Tests: 200 instances sharing 2 `customerId` values → finding; 200 distinct → none. 60 `ObjectMapper` → `client-churn`; 3 → none. 50 identical strings → duplicate-strings waste; boxed `Integer`s → boxed waste.
- [ ] Implement, test, commit.

### Task 4: IPC + TS

- [ ] Append Tauri command `findings` (blocking, clones the report); append TS types, `api.findings()`, mock case; vitest `findings sends no arguments`.
- [ ] `pnpm build`, vitest, commit.
