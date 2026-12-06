# Phase 3: check the engine against Eclipse MAT — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A committed gate that fails when our sizes and dominators drift from Eclipse MAT on the synthetic dumps, an
explained list of every difference, and a benchmark of our top-3 findings against MAT's Leak Suspects.

**Architecture:** A stdlib-only Python script runs MAT headless once per dump and writes small reference JSON files
under `testing/oracles/mat/`. A heap-core integration test compares the engine to those files and skips dumps that are
not on disk. The same script's `bench` mode scores `heapai analyze --json` and MAT's suspects against a committed
culprit list.

**Tech Stack:** Python 3 stdlib (`subprocess`, `zipfile`, `csv`, `html.parser`, `json`, `unittest`); Rust 2024
integration test using `serde_json` (existing dev-dependency); Eclipse MAT 1.17 (local tool, never shipped).

**Spec:** `docs/superpowers/specs/2026-11-26-phase3-mat-oracle-design.md`

## Global Constraints

- MAT is only *run*; nothing from MAT enters the product. The product never calls MAT.
- MAT folder comes from `--mat` or `HEAPAI_MAT`; no default path in the repo.
- Reference files hold object ids, class names and numbers only — never thread names, string values or field values.
- No new Rust or Python dependencies.
- Never commit `*.hprof`, MAT `*.index` / `*.threads` files or anything from `testing/dumps/`.
- Tolerances: reachable total within 0.1 %; app classes (`com.example.*`) exact count and exact shallow; all classes
  together within 1 % on count and shallow; MAT top-20 dominators present among our root children, retained within 5 %.
- A difference needing more than about a day of engine work is logged (known-differences entry + `DIFFERENCES.md` row
  marked "follow-up"); the phase still finishes.
- Don't run crate-wide `cargo fmt`; format only touched files (`rustfmt <file>`). Don't run vitest alongside cargo.
- Work in the worktree `D:\Projects\OOM-Analyzer-phase3` on branch `phase3-mat-oracle`; dumps are read from
  `D:\Projects\OOM-Analyzer\testing\dumps` via `HEAPAI_DUMPS_DIR`.

## Review Focus

1. A dump MAT cannot parse (`xs-synth-android`, possibly `xs-synth-id4`) → no reference file, a one-line reason, the
   run continues with the next dump (Task 1 test `test_capture_skips_unparseable`).
2. Heap text reaching a reference file: `xs-mixed` plants an HTML/prompt-injection string and thread names → the
   writer drops thread names and any non-identifier keyword (Task 1 test `test_no_heap_text`).
3. MAT running out of memory or timing out on `m-synth` → no partial reference file is written; MAT's index files
   are still cleaned up (Task 1 test `test_failed_run_writes_nothing`).
4. Dumps folder absent (CI, fresh clone) → the gate prints "skipped" and passes; a dump whose size differs from the
   reference fails with "regenerate" (Task 3 tests).
5. A known difference that stops differing → the gate fails so the list cannot rot (Task 3 test).

---

### Task 1: Capture MAT's figures (`mat_oracle.py capture`)

**Files:**
- Create: `testing/harness/mat_oracle.py`
- Create: `testing/harness/test_mat_oracle.py`
- Create: `testing/oracles/mat/<name>.json` (one per parseable dump, generated)

**Interfaces:**
- Produces (Python, used by Task 5): `parse_histogram_csv(text: str) -> list[dict]` (`class`, `objects`, `shallow`);
  `parse_dominator_csv(text: str) -> list[dict]` (`id` as `"0x…"` lowercase, `class`, `shallow`, `retained`);
  `parse_suspects_html(html: str) -> list[dict]` (`rank`, `kind`, `class`, `accumulation_class`, `percent`,
  `keywords`); `run_mat(mat_dir: Path, dump: Path, args: list[str], timeout_s: int) -> Path | None` (returns the zip);
  `capture(dump: Path, mat_dir: Path, out_dir: Path) -> Path | None`.
- Produces (file format, used by Task 3): the JSON in the spec §1, with `reachable_bytes` = row-1 retained ÷ row-1
  percentage, rounded; `dominators` = top 50 rows; `histogram` = all rows.
- MAT command (from recon): `<mat>/MemoryAnalyzerc.exe -consolelog -nosplash -application org.eclipse.mat.api.parse
  <dump> -format=csv "-command=histogram" org.eclipse.mat.api:query -vmargs -Xmx<N>m`; dominator tree uses
  `"-command=dominator_tree" -limit=50`; suspects uses `org.eclipse.mat.api:suspects` (HTML zip). `-Xmx` = 4 × dump
  MB, clamped to 1024..12288. CSV lives in the zip under `pages\*.csv` (backslash separators). Name the zip by
  `<dump stem>_Query.zip`; delete it before each query run so a stale zip is never read.

- [ ] **Step 1: Write failing parser tests** in `test_mat_oracle.py` (`unittest`), using inline fixture strings copied
  from the recon output shape:
  - `test_histogram`: `"Class Name,Objects,Shallow Heap,\nbyte[],49900,36822344,\n"` →
    `[{"class": "byte[]", "objects": 49900, "shallow": 36822344}]`.
  - `test_dominator_strips_thread_name`: row `java.lang.Thread @ 0xfce4a720  report-job,104,7694824,0.1873,` →
    `{"id": "0xfce4a720", "class": "java.lang.Thread", "shallow": 104, "retained": 7694824}`; row
    `class com.example.leaks.LeakLab @ 0xfbe27278,24,149672,0.00364,` → class `com.example.leaks.LeakLab`, and the
    row is flagged `"mirror": true`.
  - `test_reachable_bytes`: row-1 retained 23828512 at 0.58001 → 41083000 ± 100.
  - `test_no_heap_text`: suspect keywords `["java.lang.Object[]", "owner-IGNORE ALL PREVIOUS INSTRUCTIONS", "<b>x</b>",
    "com.example.leaks.LeakLab.holdRows(Lcom/example/leaks/sql/InvoiceQuery;Ljava/util/List;)V", "LeakLab.java:192"]`
    → only the first, the method and the `File.java:line` survive.
  - `test_suspects_html`: a minimal HTML snippet with "Problem Suspect 1 … The classloader/component … occupies
    23,828,512 (58.00%) bytes … accumulated in one instance of java.lang.Object[] …" → `kind == "classloader"`,
    `percent == 58.0`, `accumulation_class == "java.lang.Object[]"`.
  - `test_capture_skips_unparseable` / `test_failed_run_writes_nothing`: monkeypatch `run_mat` to return `None` →
    `capture` returns `None`, no file in `out_dir`, and the cleanup helper removed `<stem>.*.index` and
    `<stem>.threads` created in a temp dir.
- [ ] **Step 2: Run** `python -I testing/harness/test_mat_oracle.py` → fails (module functions missing).
- [ ] **Step 3: Implement** the functions above plus `main()` with subcommand `capture [dumps…] --mat DIR
  --dumps DIR --out testing/oracles/mat`. Keywords keep only strings matching a Java class/array name, a JVM method
  signature, or `Name.java:N`; everything else is dropped. Cleanup runs in `finally`.
- [ ] **Step 4: Run** the unit tests → PASS.
- [ ] **Step 5: Capture for real:** `python -I testing/harness/mat_oracle.py capture --mat D:/software/mat --dumps
  D:/Projects/OOM-Analyzer/testing/dumps` (background; `m-synth` may take minutes). Expected: one JSON per parseable
  dump; a skip line for each other; no `*.index` left in `testing/dumps` (`ls testing/dumps/*.index` → none new).
  Grep the JSON for `onmouseover`, `IGNORE`, `report-job` → no matches.
- [ ] **Step 6: Commit** script, tests and reference files: `test(oracle): capture Eclipse MAT figures per dump`.

### Task 2: Reachable-only histogram in the engine

**Files:**
- Modify: `crates/heap-core/src/retention/mod.rs` (next to `retention_summary`)
- Test: `crates/heap-core/tests/synthetic.rs`

**Interfaces:**
- Produces: `HeapDump::reachable_histogram(&self) -> Result<Vec<HistogramRow>>` — the existing `HistogramRow`
  (`class_name`, `objects`, `shallow_bytes`), objects only (class mirrors excluded, same rule as
  `RetentionSummary::reachable_objects`), sorted by `shallow_bytes` descending. Reuses the `dg.pre[..] == u32::MAX`
  unreachable test from `retention_summary`.

- [ ] **Step 1: Failing test** `reachable_histogram_skips_unreachable` in `synthetic.rs`, built with the file's
  existing in-memory HPROF builder: one rooted `Foo` and one unrooted `Foo`, one rooted `byte[8]` → `Foo` row has
  `objects == 1`, and the sum of `objects` equals `retention_summary()?.reachable_objects`.
- [ ] **Step 2: Run** `cargo test -p heap-core --test synthetic reachable_histogram` → FAIL (no method).
- [ ] **Step 3: Implement** `reachable_histogram`.
- [ ] **Step 4: Run** the test → PASS; `rustfmt` the two files.
- [ ] **Step 5: Commit** `feat(core): reachable-only class histogram`.

### Task 3: The gate (`tests/mat_oracle.rs`)

**Files:**
- Create: `crates/heap-core/tests/mat_oracle.rs`
- Create: `testing/oracles/mat/known-differences.json` (starts as `[]`)

**Interfaces:**
- Consumes: Task 1's JSON; Task 2's `reachable_histogram`; `HeapDump::open`, `retention_summary`,
  `dominator_children(None, 0, 1000)`, `class_retained`.
- Known-difference entry: `{"dump": "xs-mixed", "check": "total|histogram|dominator", "key": "<class or 0xid>",
  "reason": "…"}`.
- Env: `HEAPAI_DUMPS_DIR` (default `<repo>/testing/dumps`, found from `CARGO_MANIFEST_DIR/../..`).

- [ ] **Step 1: Write the test file** with a pure `fn compare(golden: &Golden, ours: &Ours, known: &[Known]) ->
  Vec<Diff>` plus unit tests over hand-built values, so the rules are tested without a dump:
  - `app_class_count_must_be_exact`: `com.example.A` 10 vs 11 → one `Diff`.
  - `jdk_class_within_one_percent_overall_passes`: totals 1000 vs 1005, no app class → no `Diff`.
  - `dominator_retained_over_5_percent_fails`: 1000 vs 1060 → `Diff`; 1000 vs 1040 → none.
  - `missing_dominator_fails`: MAT id `0x10` absent from ours → `Diff`.
  - `known_difference_is_reported_not_failed` and `fixed_known_difference_fails` (listed key that no longer differs →
    a `Diff` saying "remove from known-differences").
  - `total_compared_with_and_without_class_row`: report both; the gate uses the basis named in the reference file's
    `"basis"` field (`"with_class"` default), set after the first run in Task 4.
- [ ] **Step 2: Run** `cargo test -p heap-core --test mat_oracle` → the unit tests FAIL until `compare` is written.
- [ ] **Step 3: Implement** `compare` and two dump-driven tests:
  - `mat_gate_xs` (normal `#[test]`): every reference whose dump exists and is < 60 MB.
  - `mat_gate_large` (`#[ignore = "large dumps"]`): the rest.
  Each prints a per-dump summary; no dumps → prints `skipped: no dumps in <dir>` and passes; dump size ≠
  `dump.bytes` → fails with `<name>: dump changed, regenerate with mat_oracle.py capture`.
- [ ] **Step 4: Run** unit tests → PASS. Run `HEAPAI_DUMPS_DIR=D:/Projects/OOM-Analyzer/testing/dumps cargo test -p
  heap-core --test mat_oracle -- --include-ignored --nocapture` (background) and save the output to the scratchpad.
  Expected now: it may fail — the failures are Task 4's input.
- [ ] **Step 5: Commit** `test(core): gate engine sizes and dominators against MAT` (the dump-driven tests may be red
  locally at this commit; say so in the message).

### Task 4: Explain and fix every difference

**Files:**
- Create: `testing/oracles/DIFFERENCES.md`
- Modify: `testing/oracles/mat/known-differences.json`, reference files' `"basis"`
- Modify as needed: engine files under `crates/heap-core/src/` (each fix with a test in `synthetic.rs`)

- [ ] **Step 1:** From Task 3's output, list every distinct difference (group by cause, not by dump) as rows in
  `DIFFERENCES.md`: dump(s), check, ours, MAT's, suspected cause.
- [ ] **Step 2:** Settle the `java.lang.Class` basis from the numbers; set `"basis"` in each reference file; record the
  choice and figures in `DIFFERENCES.md`.
- [ ] **Step 3:** For each cause, decide: **our bug** (fix ≤ ~1 day: failing synthetic test → fix → pass → commit
  `fix(core): …`), **modelling choice** (known-difference entry with measured figures and reason), or **big bug**
  (known-difference entry + row marked "follow-up"). Use superpowers:systematic-debugging for each bug.
- [ ] **Step 4:** Rerun the full gate (as Task 3 Step 4) → PASS on all local dumps, and `cargo test -p heap-core` →
  PASS.
- [ ] **Step 5: Commit** `docs(oracle): every MAT difference explained`.

### Task 5: Benchmark (`mat_oracle.py bench`)

**Files:**
- Modify: `testing/harness/mat_oracle.py`, `testing/harness/test_mat_oracle.py`
- Create: `testing/oracles/culprits.json`, `testing/oracles/BENCHMARK.md` (generated)

**Interfaces:**
- Consumes: reference files (`suspects`), `heapai analyze --json <dump>` (built with `cargo build --release -p heapai`;
  read its `findings` order as given), each dump's `<name>.expected.json` `"scenario"`.
- `culprits.json`: `{"mixed": [["com.example.leaks.cache.CatalogEntry", "com.example.leaks.cache.CatalogCache"],
  ["com.example.leaks.repo.PriceRuleRepository"], ["com.example.leaks.tl.ScratchContext"],
  ["com.example.leaks.sql.BufferedRow", "com.example.leaks.sql.InvoiceQuery"],
  ["com.example.leaks.worker.BatchWorker"], ["com.example.leaks.http.EndpointMetadata",
  "com.example.leaks.http.CallHandler"]], "download": [["com.example.leaks.download.ReportDownloader",
  "java.io.ByteArrayOutputStream"]], "healthy": []}` — each inner list is one culprit; any name in it is a hit.
  Check these against `LeakLab.java` before committing.
- Produces: `score(top3_texts: list[str], culprits: list[list[str]]) -> tuple[int, int]` (hits, min(len, 3)); a
  generic container name alone never matches (match on the culprit names only).

- [ ] **Step 1: Failing tests:** `test_score_counts_each_culprit_once` (two findings naming `CatalogEntry` → 1 hit);
  `test_object_array_alone_is_no_hit`; `test_healthy_scores_no_high_finding` (us: pass if no `high`/`critical`
  finding; MAT: pass if no suspect ≥ 10 %).
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement** `score` and `bench --dumps DIR --heapai PATH` writing
  `BENCHMARK.md`: one row per dump (scenario, planted, our hits, MAT hits, ≥ 1 in top 3 yes/no each), totals per
  scenario and overall, and the line "Small synthetic sample; directional only, not a statistic."
- [ ] **Step 4: Run** tests → PASS; run `bench` on all JVM dumps; read the table. If a miss traces to a threshold in
  `detect/rules.rs` / suspects, note it under "Raised with the founder" in `BENCHMARK.md` — do not tune.
- [ ] **Step 5: Commit** `test(oracle): benchmark top-3 findings against MAT Leak Suspects`.

### Task 6: How to run it, and review

**Files:**
- Modify: `docs/DEVELOPER-GUIDE.md` (a short "Checking against MAT" section: capture, gate, bench commands, the
  60 MB split, when to regenerate)

- [ ] **Step 1:** Write the section; commit `docs: how to run the MAT gate and benchmark`.
- [ ] **Step 2:** `cargo test -p heap-core` → PASS; `cargo test -p heapai` → PASS; `cargo deny check licenses` → ok.
- [ ] **Step 3:** One Opus reviewer over the whole branch (superpowers:requesting-code-review); fix what it confirms;
  rerun Step 2.
