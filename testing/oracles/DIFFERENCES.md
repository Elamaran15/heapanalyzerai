# Engine vs Eclipse MAT — every difference, explained

MAT 1.17.0 on the synthetic dumps from `testing/harness/make_dumps.py` and `synth_hprof.py` (2026-11-26).
The gate is `crates/heap-core/tests/mat_oracle.rs`; accepted items are in `mat/known-differences.json`.
Where the dump came with a JVM class histogram (`<name>.histo.txt`, taken by `jcmd` at dump time), it is the
tie-breaker: it is what the JVM itself says.

## Result

| Dump | Reachable bytes, without `Class` | Objects | Gate |
|---|---|---|---|
| xs-mixed | 0.001 % | 162,918 vs 162,919 | pass |
| xs-healthy | 0.000 % | 17,557 vs 17,558 | pass |
| xs-download-oom | 0.000 % | 14,139 vs 14,140 | pass |
| s-mixed | 0.000 % | 216,142 vs 216,143 | pass |
| s-download-oom | 0.000 % | 14,139 vs 14,140 | pass |
| xs-mixed-nocoops | 2.04 % (MAT over-counts, see 3) | 162,912 vs 162,913 | pass, with 3 waived size checks |
| m-synth | 33 % (no JVM truth, see 5) | 10,002,001 vs 10,002,002 | pass, with 3 waived size checks |
| xs-synth-android | — | — | not gated: MAT hangs on it (killed after 5 min) |
| xs-synth-id4 | — | — | not gated: MAT reports several snapshots in the file |

All app classes (`com.example.*`) match MAT exactly in count and shallow size on every dump, except item 4.
MAT always counts one object more than we do (0.001–0.007 %, inside the 1 % tolerance). Not traced: follow-up.

## Differences

| # | Where | Ours | MAT | JVM | Cause | Outcome |
|---|---|---|---|---|---|---|
| 1 | `java.lang.Class` row, all dumps (xs-mixed shown) | 1,165 mirrors, 99,064 B | 1,105, 15,832 B | 1,165, 143,264 B | HPROF has no size for a class mirror. We estimate a `Class` instance plus its statics (a lower bound); MAT counts 16 B each and skips some. Ours is closer to the JVM. | **Basis:** the gate compares totals and the overall histogram **without** the `Class` row (with it, totals differ by 0.04–0.37 %). The row itself is still gated: `class_row` entries in `known-differences.json` record our figure per dump, and any change from it fails. |
| 2 | Thread objects in the dominator tree (9 threads over 6 dumps, e.g. `report-job`) | retains ~224 B | retains the frame locals (MBs) | — | MAT treats a thread as holding what its stack frames hold. We keep each frame local as its own GC root, so the thread retains only itself. Thread memory is shown per thread elsewhere (phase 2c). | Known difference, **follow-up**: route frame roots through their thread so the dominator tree agrees. Affects suspects, so not a one-day change. |
| 3 | xs-mixed-nocoops sizes | `HashMap$Node` 708,000 B, `Integer` 194,144 B | 849,600 B, 291,216 B | 708,000 B, 194,144 B | MAT sizes `-XX:-UseCompressedOops` objects with 16-byte headers, but JDK 21 keeps compressed class pointers (12-byte headers). The JVM agrees with us. | Known difference (`total`, `overall_bytes`, `dominator_retained` waived for this dump; counts and missing-dominator checks still gate). MAT is wrong here. |
| 4 | `BatchWorker` (a `Thread` subclass) | 112 B / 168 B (coops / nocoops) | 112 B / 176 B | 120 B / 176 B | HotSpot adds fields to `Thread`, `MemberName`, `ResolvedMethodName`, `Module` and class loaders that HPROF does not record. Both tools under-count those objects by 8–16 B; MAT happens to hit 176 through its bigger header. | Known difference (nocoops only), **follow-up**: model VM-injected fields per JDK version (read `java.version` from the dump's system properties). A few bytes per object; no effect on findings. |
| 5 | m-synth (hand-written dump) | 32 B per `Node` | 48 B | none | No JVM behind it: we infer compressed oops from object spacing, MAT assumes an uncompressed layout. | Known difference (`total`, `overall_bytes`, `dominator_retained` waived); counts and dominator membership still gate. |
| 6 | Three small JDK subtrees: `LeakLab` mirror (download dumps), one `LambdaForm` (xs-healthy) | 3,896 B; 6,816 B | 3,680 B; 6,024 B | — | Part is item 1 (mirror 96 B vs MAT's 24 B). The rest, a few hundred bytes, was not traced. | Known difference, **follow-up**: diff the two retained sets. Each is under 7 KB. |

No engine bug was found that needed fixing inside this phase. The phase's engine change is the reachable-only
histogram (`HeapDump::reachable_histogram`), which makes the comparison like for like.
