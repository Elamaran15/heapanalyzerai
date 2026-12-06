# Benchmark notes (hand-written; `BENCHMARK.md` is generated)

## Raised with the founder — not tuned in phase 3

1. **Healthy dump gets a Critical.** On `xs-healthy` the `suspect` detector (phase 2b) reports
   "`java.util.ArrayList` retains 15.1 MB; accumulation point … `BoundedLru`" as Critical. `BoundedLru` is the
   control: a correctly bounded LRU cache (`expected_high_findings: 0`). It holds 96 % of a 16 MB heap, so the
   share rule fires. MAT flags it too (96 % suspect). Options: cap suspect severity when the accumulation point is a
   bounded collection (`removeEldestEntry` override / LRU shape), or require a minimum absolute size before Critical.
2. **Two cards for one culprit push others out of the top 3.** On the `mixed` dumps the top 3 are
   `static CatalogCache.ENTRIES` (rule) + "1,792 instances of `CatalogEntry`" (suspect) — the map and its entries —
   then `PriceRuleRepository$1` (rule) + "1,200 instances of `PriceRuleRepository`" (suspect). The 2b fold merges a
   suspect into a rule only on the same object or class, not on owner/element (`CatalogCache` → `CatalogEntry`) or
   outer/inner (`$1` → outer) relations. Folding those would bring the ThreadLocal, JDBC and client-churn culprits
   into the top 3.

## How MAT is scored

MAT's top 3 suspects, matched on their class, accumulation class, keywords and the class names their text points
at (`<class> @ 0x…`). On `mixed`, MAT's suspects are "the app class loader" (accumulated in `Object[]`), "12
`Thread` instances", and the `report-job` thread; only the last names a planted class (`InvoiceQuery`).
On `download`, MAT's single suspect is the `report-download-worker` thread with "accumulated in one `byte[]`" and
the frame `java.util.Arrays.copyOf`; `ReportDownloader` appears only behind its "See stacktrace" link, so it scores
no hit. Our top 3 names `ReportDownloader`.

## Result in one line

Ours 7/12, MAT 3/12 over the six JVM dumps (one healthy, two download, three mixed variants). Both miss the healthy
control (note 1). Directional only.
