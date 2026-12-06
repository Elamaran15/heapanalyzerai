# Phase 3: check the engine against Eclipse MAT — design

Date: 2026-11-26. Status: design for approval.
Follows phases 2a–2c (the engine). Branch `phase3-mat-oracle`, cut from `main` (2c's thread work is not needed).

## Intent

Phases 2a–2c changed what the engine says about a dump. Nothing yet shows that its numbers agree with the tool
Java developers already trust. Phase 3 does that in two steps the founder chose, in this order:

1. **Gate.** Our sizes and dominators match Eclipse MAT on our synthetic dumps, within the tolerances in
   `docs/06-TEST-STRATEGY.md` §7. Every difference is either fixed (our bug) or written down with the reason
   (a modelling choice).
2. **Benchmark.** On the same dumps, our top-3 findings name the planted culprit at least as often as MAT's Leak
   Suspects do. This is the first measurement toward the GA goal of "≥ MAT Leak Suspects + 25 pts" (PRD §11.2,
   test strategy §8). With ~10 dumps it is directional, not a statistic (doc 05, item 04-5).

## Goals

- A repeatable way to capture MAT's figures for each dump, saved as small committed reference files.
- A Rust test that fails when the engine drifts from those figures.
- An explained list of every remaining difference.
- A benchmark table: per dump, did we and did MAT get the culprit into the top 3.

## Non-goals

- Threshold tuning. If the benchmark shows a miss caused by a threshold, it is reported and raised with the
  founder, not tuned in this phase.
- Comparing thread or deadlock findings (MAT has no equivalent).
- Real or design-partner dumps (none committed; `real_dumps.rs` stays as is).
- CI running MAT. CI has neither MAT nor dumps; the test skips there.

## Anti-goals

- Any MAT code, jar or output format inside the product. MAT is only *run* as an oracle (P1). The product never
  calls MAT.
- Heap text in committed files. Reference files hold object ids, class names and numbers only, never thread names,
  string values or field values. (The `mixed` dumps plant an HTML/prompt-injection string on purpose.)
- "Fixing" a difference by bending our numbers toward MAT without understanding it.
- A large engine rewrite folded silently into this phase. **Founder's ruling:** a fix bigger than about a day is
  logged (a `known-differences.json` entry plus a row in `DIFFERENCES.md` marked "follow-up") and the phase still
  finishes; the fix becomes its own follow-up.
- HeapLens (Apache-2.0, Rust engine) is not a second benchmark column in this phase: it has no Windows CLI and would
  have to be built from source. Its feature lead (query language, compare, disk-backed mode) belongs to the GA
  roadmap. Its README publishes no comparison with MAT, which this phase provides for us.

## Constraints

- MAT 1.17 is installed locally at `D:\software\mat` (founder's download, EPL-2.0, used as a tool only). The script
  takes the MAT folder from `--mat` or `HEAPAI_MAT`, no default path baked into the repo.
- Dumps live in `testing/dumps/` (gitignored). Never commit `*.hprof` or MAT's `*.index` files.
- No new Rust or Python dependencies: Python stdlib only; Rust test uses `serde_json` (already a heap-core
  dev-dependency).
- Windows; MAT's default `-Xmx1024m` is too small for `m-synth` (≈1 GB); the script raises it.

## What recon showed (MAT 1.17 on `xs-mixed.hprof`)

- Headless run: `MemoryAnalyzerc.exe -consolelog -application org.eclipse.mat.api.parse <dump> -format=csv
  "-command=<query>" org.eclipse.mat.api:query` writes `<dump>_Query.zip` holding `pages/*.csv`. ~19 s per XS dump.
  `org.eclipse.mat.api:suspects` writes `<dump>_Leak_Suspects.zip` (HTML).
- `histogram` CSV: `Class Name,Objects,Shallow Heap`. `dominator_tree` CSV:
  `Class Name,Shallow Heap,Retained Heap,Percentage`, where Class Name is `<class> @ 0x<id>[  <thread name>]`.
  MAT's `0x…` is the HPROF object id, so objects match ours one to one.
- Heap total agrees: MAT ≈ 41.08 million bytes; our CLI prints 39.2 MB, which is MiB.
- Counts differ because **MAT drops unreachable objects by default** (`String`: MAT 15,820, us 15,969;
  `byte[]` 49,900 vs 50,051). The gate compares reachable objects only.
- MAT's three suspects on `xs-mixed`: the app class loader (58 %, accumulated in one `Object[]`), thread
  `report-job` (18.7 %, `InvoiceQuery` at `LeakLab.java:192`), 12 `Thread` instances (15.3 %).

## Approaches (the founder picked A)

- **A. Reference files + Rust test (chosen).** A Python script runs MAT once per dump and saves its figures as JSON;
  a heap-core test compares the engine to them. The gate then fails like any test; MAT reruns only when dumps
  change. Cost: two pieces, and reference files go stale if dumps are regenerated (detected, see below).
- B. One Python script comparing live every run. Simplest, but slow, easy to forget, results in a gitignored folder.
- C. A `heapai compare-mat` command. Ruled out: puts MAT in the product.

## Design

### 1. Capture: `testing/harness/mat_oracle.py capture`

For each `testing/dumps/*.hprof` (or the dumps named on the command line):

1. Run MAT on the dump in place with `-vmargs -Xmx<N>` (my call: 4× dump size, min 1 GB, max 12 GB) and three
   queries: `histogram`, `dominator_tree` (top 50 rows), and the `suspects` report. MAT writes its index files and
   zips next to the dump; the script deletes `<dump>.*.index`, `<dump>.threads` and the zips after reading them
   (my call).
2. Write `testing/oracles/mat/<name>.json`:
   ```json
   {
     "mat_version": "1.17.0.202606011933",
     "dump": {"name": "xs-mixed", "bytes": 46450000},
     "reachable_bytes": 41083000,
     "histogram": [{"class": "byte[]", "objects": 49900, "shallow": 36822344}, ...],
     "dominators": [{"id": "0xfbe26db0", "class": "jdk.internal.loader.ClassLoaders$AppClassLoader",
                     "shallow": 96, "retained": 23828512}, ...],
     "suspects": [{"rank": 1, "kind": "classloader|thread|instances|object",
                   "class": "java.lang.Object[]", "accumulation_class": "java.lang.Object[]",
                   "percent": 58.0, "keywords": ["..."]}]
   }
   ```
   Thread names after the `@ 0x…` are stripped. Suspect `keywords` keep class and method names only; any keyword
   that is not a Java identifier/class/method shape is dropped (heap text never reaches the file).
   `reachable_bytes` = retained of the virtual root, from MAT's percentages (retained ÷ percentage of row 1).
3. A dump MAT cannot parse (e.g. `xs-synth-android`) gets no reference file; the script prints why.

### 2. Gate: `crates/heap-core/tests/mat_oracle.rs`

For each `testing/oracles/mat/*.json` whose dump exists in `testing/dumps/` (or `HEAPAI_DUMPS_DIR`):

- **Stale check:** dump byte size differs from `dump.bytes` → fail with "regenerate with mat_oracle.py capture".
- **Reachable total:** our virtual-root retained size equals `reachable_bytes` within 0.1 %.
- **Histogram (reachable objects only):** for every class in MAT's histogram — app classes (`com.example.*`) exact
  count and exact shallow; all classes together within 1 % on count and on shallow (T1). Needs a reachable-only
  per-class count from the engine (see "left to the builder").
- **Dominators:** MAT's top 20 ids appear among our top-level dominator children (`dominator_children(None, …)`),
  and each one's retained size is within 5 % (T2).
- **Same basis (my call, from the builder check):** our reachable total includes class-mirror bytes
  (`retention/mod.rs`) and MAT sizes `java.lang.Class` its own way. The total and the 1 % histogram check are
  computed both with and without the `java.lang.Class` row; the first capture decides which basis is used, and
  that choice is written in `DIFFERENCES.md`. A `Class` gap is never hidden by a blanket entry: it gets its own
  known-difference with the measured figures.
- **Known differences:** `testing/oracles/mat/known-differences.json` lists accepted differences
  (`{dump, check, class_or_id, reason}`). A listed item is reported, not failed; an item that no longer differs fails
  the test, so the list cannot rot.

Scheduling (my call): the test is a normal `#[test]` for dumps under 60 MB (the XS tier) so `cargo test -p
heap-core` exercises the gate whenever the dumps are present, and `#[ignore]` for larger dumps (run with
`-- --ignored`). With no dumps it prints "skipped: no dumps" and passes, so CI stays green.

### 3. Explain and fix

`testing/oracles/DIFFERENCES.md`: one row per difference found — dump, check, our figure, MAT's, cause, and
whether it was fixed (commit) or accepted (with entry in `known-differences.json`). Engine fixes follow TDD with a
synthetic in-memory test in `synthetic.rs` that reproduces the case, as in earlier phases.

### 4. Benchmark: `testing/harness/mat_oracle.py bench`

- Ground truth: `testing/oracles/culprits.json`, committed, keyed by scenario (`download`, `mixed`, `healthy`, …):
  the classes that count as naming the culprit (e.g. `mixed`: `CatalogEntry`/`CatalogCache`,
  `BufferedRow`/`InvoiceQuery`, `PriceRuleRepository`, `EndpointMetadata`/`CallHandler`, `ScratchContext`).
  A dump's scenario comes from its `.expected.json` `"scenario"`. `healthy` has no culprit: the score is "no High
  finding" for us, "no suspect above 10 %" for MAT.
- Ours: `heapai analyze --json <dump>`, top 3 findings by the order the report gives; a hit is a culprit class named
  in a finding's title or evidence.
- MAT's: the reference file's top 3 suspects; a hit is a culprit class in its class, accumulation class or keywords.
- **Score (my call, from the builder check):** top-3 recall per dump = culprits named in the top 3 ÷
  min(culprits planted, 3); the table also shows "≥ 1 culprit in top 3" (yes/no). A MAT suspect such as "app class
  loader, accumulated in `Object[]`" is a hit only if its accumulation class or keywords name a culprit class; a
  generic container (`Object[]`, `HashMap`) alone is not a hit, for us or for MAT.
- **Dumps (my call):** the JVM dumps from `make_dumps.py` (`mixed` ×4 variants, `download` ×2, `healthy`). Each
  variant is a row; totals are given per scenario as well, so four `mixed` variants are not read as four independent
  samples. `synth_hprof.py` dumps (scenario `synthetic`, no planted culprit) are in the gate only.
- Culprits may reuse `heapai bench`'s `"ai": {"real": [...]}` lists where they already exist (builder's call).
- Output: `testing/oracles/BENCHMARK.md` (committed): per dump, culprits planted, hit by us / by MAT, and the totals,
  with a line saying the sample is small and the result directional.

## Left to the builder

- How the engine exposes reachable-only per-class counts (a test-only helper over the retention graph, or an
  existing API) — keep it out of the product surface unless an existing type already fits.
- MAT `-Xmx` sizing details and how the script finds `MemoryAnalyzerc.exe`.
- Parsing the Leak Suspects HTML (stdlib `html.parser`).
- Exact list of culprit classes per scenario, read from `testing/fixtures/java` sources and the expected files.

## Done

- Reference files for every dump MAT can parse, committed.
- `cargo test -p heap-core --test mat_oracle -- --include-ignored` green on all local dumps.
- `DIFFERENCES.md` and `BENCHMARK.md` committed; any threshold-caused miss raised with the founder.
- One Opus review at the end; `cargo test -p heap-core` green.
