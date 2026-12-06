# B: detectors, severity and fix guidance: design

**Status:** decisions delegated by the roadmap session. **Date:** 2026-11-04.
**Authority:** [roadmap](2026-10-30-mvp-completion-roadmap-design.md) §3 row B and §5, [PRD](../../04-PRD.md) §6.3 and FR-FIX-01, [03 architecture](../../03-ARCHITECTURE-TECH-STACK.md) §3.5–3.6.

## 1. Scope

MVP detectors (PRD §6.3, "Detectors (8)"), all written by us from generic shapes:

| Id (`detector`) | PRD | Shape we look for |
|---|---|---|
| `crash-site` | FR-DET-01 | Wraps the existing `crash_site()` as a finding. |
| `full-buffering` | FR-DET-02 | A large object (1) held as a frame local on a stack that is inside a buffering call (`toByteArray`, `readAllBytes`, `readNBytes`, `getBytes`, `…AsBytes`, `ByteArrayOutputStream.*`), or (2) a `java.io.ByteArrayOutputStream`, or (3) a class whose simple name contains `ResultSet` (fully read JDBC rows), retaining a large amount. |
| `per-key-duplication` | FR-DET-03 | A non-JDK class with ≥ 100 instances whose key-like field (`id`, `key`, `name`, `code`, or a name ending `Id`/`Key`) has ≥ 10× fewer distinct values than instances. |
| `captured-outer` | FR-DET-04 | A class with a `this$0` field whose instance is the immediate dominator of its outer object, and that outer retains a large amount. |
| `static-collection` | FR-DET-05 | A static field whose value is a collection (`java.util.*` Map/List/Set/Queue/Deque, or a class name ending `Map`, `List`, `Set`, `Cache`, `Queue`) retaining a large amount. |
| `engine-waste` | FR-DET-07 | Three findings: duplicate strings, empty collections with allocated storage, boxed primitives; each only when its waste is ≥ 1 % of shallow heap. |
| `client-churn` | FR-DET-08 | ≥ 50 instances of a class whose simple name is a known heavyweight client or factory (`ObjectMapper`, `*HttpClient`, `OkHttpClient`, `ManagedChannel*`, `RestTemplate`, `WebClient`, `Gson`, `JAXBContext`, `SSLContext`, `*ConnectionPool`, `*DataSource`, `*SessionFactory`). |
| `thread-local` | FR-DET-10 | A `ThreadLocalMap` entry value on a thread that retains a large amount; severity one step higher when the thread name looks pooled (`threads::pool_key` differs from the name). |

"Large" = retained ≥ max(1 MiB, 1 % of reachable bytes). Out of scope (PRD GA/v1.1/v2): FR-DET-11…15.

## 2. Contract (consumed by C, F, G)

```rust
pub struct FindingReport { pub findings: Vec<Finding>, pub runs: Vec<DetectorRun> }
pub struct DetectorRun  { pub detector: &'static str, pub status: RunStatus /* ok|failed|timed_out */, pub ms: u64, pub message: Option<String> }
pub struct Finding {
    pub id: String,              // stable fingerprint, e.g. "static-collection:com.a.Cache.ENTRIES"
    pub detector: &'static str,
    pub severity: Severity,      // critical|high|medium|low
    pub title_plain: String,
    pub title_expert: String,
    pub evidence: Vec<Citation>,
    pub retained_bytes: u64,     // for waste findings: the wasted bytes
    pub fix: FixGuidance,
}
#[serde(tag = "kind")] pub enum Citation {
    Object { id, class_name, retained_bytes: Option<u64> },
    Class  { class_name, instances, retained_bytes: Option<u64> },
    Field  { class_name, field, is_static },
    Frame  { thread_serial, frame_index, class_name, method, line: Option<u32> },
    Count  { label, value },
}
pub struct FixGuidance { pub summary: String, pub steps: Vec<String>, pub before: String, pub after: String } // Java snippets, written by us
```

Refinement of roadmap §5: `HeapDump::findings() -> &FindingReport` (not a bare list) so the UI can show
which detectors failed or timed out (FR-DET-16). Findings are sorted by severity, then retained bytes.
The report is cached per size model (reset in `set_size_model`, like the other caches).

Tauri: `findings() -> FindingReport`. TS: matching types in `ipc/types.ts`, `api.findings()`, and a mock.

## 3. Isolation (FR-DET-16)

Each detector is a plain `fn(&Ctx) -> Result<Vec<Finding>, Stop>` run under `std::panic::catch_unwind`
with its own deadline (default 30 s). Loops call `ctx.check()?` which returns `Stop::Timeout` after the
deadline; partial results are dropped. A panic becomes `failed` with the panic message; a retention
error (`HeapError`) becomes `failed` for detectors that need retained sizes, while the others still run.
Nothing a detector does can make `findings()` fail. The workspace has no `panic = "abort"` profile.

## 4. Severity (FR-DET-17)

From retained share of reachable bytes: ≥ 30 % critical, ≥ 10 % high, ≥ 1 % medium, else low.
`crash-site` is critical when certain, high when likely. Waste findings are low, medium at ≥ 10 %.

## 5. Untrusted heap text

Titles name classes, fields and sizes only. They never include String values or thread names (both are
heap data); citations carry object ids and thread serials so the UI shows values through D's masking.
Everything is plain text; the UI never renders it as HTML.

## 6. Fix guidance (FR-FIX-01)

One static `FixGuidance` per detector (engine waste: one per kind), written by us: a one-line summary,
2–4 steps and a short before/after Java example. No AI involved.

## 7. Testing

Synthetic dumps built in memory with the retention test `DumpBuilder`: one positive and one negative case
per detector, plus isolation tests (a panicking detector and a zero-deadline detector leave the others'
findings intact). vitest covers the `findings` IPC arguments.

## 8. Not done here

CLI/MCP output of findings (G and F consume the API), the Findings UI (C), code anchors on findings (C joins
I's `code_anchor` with citations), persistence in `meta.sqlite`.
