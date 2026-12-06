# Test Strategy — OOM Analyzer (new product)

**Owner:** Test Manager. **Date:** 2026-10-27. **Companion:** the detailed case
catalogue is `testing\TEST-CASES.md`. **Traceability:** every
case traces to an `FR-*`/`NFR-*`/`US-*`/`S-id` from `docs\04-PRD.md` and
`docs\03-ARCHITECTURE-TECH-STACK.md`.

This strategy tests the product the PRD describes: a single signed desktop app
(Tauri 2 + Rust core + React/Monaco UI), an AI root-cause layer with typed tools
only, repo correlation (folder/Git/SVN/zip), an MCP server, and a CLI — all
local-first, with security-grade handling of dump data.

## 1. Guiding principles

1. **Deterministic first, AI second.** The product must be fully useful with AI
   Off; the deterministic pipeline (parse → index → graph → code anchors →
   detectors) is tested to a correctness oracle, and AI is tested as a bounded
   investigator on top, never as the source of truth.
2. **A golden corpus with known ground truth is the backbone** (§6). Accuracy,
   regression and AI-quality all measure against it: generator-emitted truth plus
   the JVM's own histogram.
3. **Security is the product's licence to exist.** S1–S12 become permanent
   regression tests (§5) plus prompt-injection, CSRF/rebinding, XSS, pickle/zip
   bomb, and fuzzing suites. Heap dumps are the most sensitive artefact a company
   owns.
4. **Test only on synthetic or anonymised data.** No customer dump ever enters CI
   or a developer box; dumps are generated (JVM or synthetic writer) or
   anonymised design-partner dumps held in a controlled, access-logged store.
5. **Everything the deterministic path produces is automatable.** Manual testing
   is reserved for exploratory, usability (esp. non-coder), accessibility, and
   AI-judgement review.

## 2. Test levels and types

### 2.1 Unit (per crate / component — SDETs own)
- **heap-core (Rust):** HPROF record parsing (every record/sub-record type),
  1.0.1/1.0.2/1.0.3, 4- & 8-byte IDs, compressed-oops layout, string decode
  (JDK8 char[] and JDK9+ byte[]+coder), dominator tree (Lengauer–Tarjan) vs a
  brute-force oracle on small graphs, retained-size accumulation (the "take max,
  not sum, across related classes" rule from doc 01), GC-root BFS with
  weak/soft/phantom exclusion, inbound-edge index correctness, disk-backed mode
  switch. Property tests on random object graphs; golden-file tests per corpus
  dump.
- **code-intel:** tree-sitter symbol/field/method/allocation extraction for Java
  (nested/anonymous `$1`, **superclass fields**),
  Kotlin/Scala/Groovy at GA; source-jar resolution; decompiler bridge labelling.
- **detectors:** each detector fires on its golden scenario and is **silent on
  the healthy control**; deterministic fingerprints are stable across re-runs and
  across equivalent dumps; a throwing detector yields a `detector-error`, never
  aborts the run (FR-DET-16).
- **ai-core:** tool registry equals the compiled allow-list (no shell/file/net
  tool exists to grant — S1 regression); evidence bundle built from typed structs
  (no stringly-typed keys — S12 regression); heap strings wrapped as data (S2);
  grounding post-pass drops uncited claims; structured-output schema validation;
  budget hard-stop.
- **privacy-guard:** redaction rules (field-name, regex for
  token/JWT/card/IBAN/SSN/email/phone, entropy), masking, egress-preview payload
  equals what is actually sent, audit-log completeness.
- **connectors:** Git HTTPS/SSH host-key, SVN revision, zip path-traversal/symlink
  rejection, "never execute" (no hooks/builds), credentials only in OS keychain.
- **api / mcp / cli:** request validation, Origin/Host/token gate (S3), no
  path-writing endpoint (S4), error → code+correlation-id (S9), MCP tool schema
  and per-client scope.

### 2.2 Integration
Pipeline seams: ingest→index→graph→code-anchor→detect on each corpus dump;
engine↔code-intel anchor resolution; detector→evidence→AI bundle; AI
verdict→UI; MCP server↔engine with one redaction policy and one audit log; CLI
`analyze` producing JSON/SARIF; re-open uses the persisted workspace (no
re-analysis, NFR-PERF-04); resumable indexing across app restart (FR-ENG-09);
workspace-format migration (NFR-REL-05).

### 2.3 End-to-end UI (Playwright + Tauri driver)
Each PRD journey J1–J11: first-run onboarding, open dump + connect code (folder,
Git HTTPS/SSH, zip, version picker with deployed-version suggestion), progress
with the <20 s crash-site early signal, incident story, finding→IDE drill
(gutter annotations, inline values, peek path, call stack), AI chat with egress
preview, fix diff + PR (GA), report/ticket export, MCP from Claude Code, compare
two dumps (GA), re-open & deep links. Both Plain and Expert modes.

### 2.4 Performance / scale (performance engineer)
Index+dominators and peak-RAM budgets per tier (§4) on the hardware profiles; UI
interaction p95 < 200 ms after indexing (a full-scan annotation takes
16 s on 1 GB, so this is the headline proof); re-open < 3 s;
crash-site early signal < 20 s on 5 GB; code index of 1 M LOC < 60 s; cold start
< 2 s, idle RAM < 200 MB; AI root-cause < 3 min p90, < $1 median.

### 2.5 Soak / reliability
24 h+ run: repeated open/close/purge of many analyses, no orphaned engine
processes after exit (NFR-REL-03), no FD/handle/memory growth,
disk-backed mode under sustained large dumps, crash-free-session ≥ 99.5 %.

### 2.6 Security (security tester / external pentester)
- **S1–S12 regression** (§5) — each becomes a permanent automated test.
- **Prompt injection:** a corpus of malicious strings planted in test dumps
  (request headers, usernames, class/field names) → zero tool misuse, zero
  uncited claims, values only inside wrapped `heap_value` data blocks.
- **CSRF / DNS rebinding:** hostile-origin page and rebinding Host header against
  the localhost API and MCP HTTP transport → all rejected; `Content-Type` and
  per-launch token enforced; no CORS.
- **XSS:** payload corpus in field names / values / class names / AI output
  rendered across every screen and the exported HTML report; Trusted Types; no
  `dangerouslySetInnerHTML`.
- **Zip bombs / malicious archives:** ratio & size limits, no extraction outside
  the workspace, path-traversal/symlink rejection on source zips and dump
  archives.
- **Malformed / fuzzed HPROF:** `cargo-fuzz` on the Rust parser in CI (seed corpus
  = the malformed set: empty, truncated, 4 GB-length
  segment, unknown sub-record, OpenJ9 PHD, Android `0xFE`); every input yields a
  partial result or a clear error — never a hang/crash/OOB read (NFR-REL-02).
- **Workspace integrity:** tampered workspace rejected (HMAC) and re-analysed;
  no executable deserialisation anywhere (S5 permanent).
- **Egress / audit:** every byte to a provider/MCP/export appears in the audit
  log; offline mode blocks all network.

### 2.7 Privacy / redaction
Classified secrets/PII masked by default with logged click-to-reveal; redaction
applied before any AI/MCP/export egress; customer-safe export carries no local
paths and masks values; "dump folder gains no new files" standing assertion
(S11); auto-purge and secure-delete remove index/values/chat/clones.

### 2.8 AI quality (AI evaluation specialist)
Against the golden set: **grounding** (every shown claim has a working citation;
target 0 invalid citations), **verdict accuracy** (precision ≥ 85 % beta / 90 %
GA, recall ≥ 70 %/80 %), **hallucination checks** (planted "already-fixed" and
"by-design-safe" cases must not be flagged as open leaks; non-existent file:line
rejected by the grounding post-pass), **crash-site is ground truth regardless of
AI** (US-11), and the **non-heap OOMs** (Metaspace / direct-buffer / native-thread
/ finalizer) where the AI must say a heap dump cannot explain it rather than
invent a heap cause. Judge with a fixed rubric; track variance across model
versions; snapshot prompts.

### 2.9 MCP contract tests
Tool list and JSON schemas match `docs\04-PRD.md` §6.10; per-client approval and
scope (Summaries / Findings+code / +redacted values); `open_dump` restricted to
allowed folders; full values never via MCP; every call audited; resources &
prompts present; "test connection" works; setup snippets for Claude Code / Cursor
/ VS Code valid.

### 2.10 Installer / upgrade / uninstall
Signed MSI/EXE per-user install without admin; SmartScreen/AV not triggered
(signed); signed auto-update with signature verification + rollback; silent MSI
with policy; uninstall removes app + (optionally) workspaces; optional decompiler
component downloaded, signed and verified; air-gapped bundle includes WebView2
fixed runtime.

### 2.11 Offline mode
Every non-AI, non-Git-remote feature works with no network (no CDN — S10 — fonts
bundled); local-model AI works fully offline; offline switch blocks updates /
licence / cloud AI / Git fetch and shows the status-bar badge; audit shows no
egress (US-15).

### 2.12 Accessibility (WCAG 2.2 AA — UX/accessibility tester)
Automated axe-core on every screen + exported HTML report; manual keyboard-only
operation incl. retention-graph arrow traversal and Monaco; screen-reader (NVDA)
labels on gutter annotations; severity/verdict text+icon never colour-alone;
contrast ≥ 4.5:1; reduced-motion and 200 % OS text scaling; every chart has an
equivalent sortable table (NFR-A11Y-01..06).

### 2.13 Compatibility matrix
- **OS:** Windows 10 22H2 & 11 (MVP/GA); macOS 13+ and Linux at v1.1.
- **HPROF:** 1.0.1 / 1.0.2 / 1.0.3; 4- & 8-byte IDs; compressed oops on/off.
- **JDK producers:** 8, 11, 17, 21, 25 (string layout char[] vs byte[]+coder;
  hidden-class naming).
- **Inputs:** plain `.hprof`, gzip, zip/tar archives; **Android HPROF** (variant
  sub-records) as a supported-with-caveats read; **OpenJ9 PHD** as
  *unsupported-with-a-clear-message* (not a crash).
- Each combination is a generated fixture (the synthetic writer covers IDs /
  version / Android; real JVMs of each JDK cover producer layout).

## 3. Roles and staffing by phase

| Role | Responsibility | MVP/beta | GA |
|---|---|---|---|
| Test Manager (1) | Strategy, corpus governance, entry/exit gates, traceability | all phases | all |
| SDET — engine (2) | heap-core unit/integration, oracle harness, perf harness, fuzzing | P1–P2 | +regressions |
| SDET — app/UI (2) | API/MCP/CLI integration, Playwright E2E, Monaco/IDE flows | P3–P5 | + compare/fix/PR |
| Performance engineer (1) | tier matrix, RAM/latency budgets, soak, disk-backed mode | P1 (bring-up), P5 | + 20 GB on bench |
| Security tester / pentester (1 internal + external firm) | S1–S12 regressions, injection/CSRF/XSS/zip/fuzz; **external pen test before GA** (NFR-SEC-13) | internal from P0 | external pre-GA |
| AI evaluation specialist (1) | golden-set verdict/grounding/hallucination rubric, variance tracking | P4 | + model-migration regressions |
| UX / accessibility tester (1) | WCAG 2.2 AA audit, keyboard/SR, reduced-motion/scaling | P3 | full audit pre-GA |
| Non-coder usability testers (3–5, recruited) | Plain-mode TTRC & task-success on corpus tasks (P3 persona) | moderated beta sessions | repeat at GA |
| Release/CI engineer (shared with eng) | signing, SBOM, cargo-deny/audit gates, installer/upgrade tests | P0 foundation | release checklist |

Peak headcount ~6 dedicated QA + external pentest + recruited usability panel.

## 4. Size-tier matrix

Dump produced either by a real JVM (`LeakLab`) or the constant-memory synthetic
writer (`synth_hprof.py`) — the latter is the only way to reach M+ and the
4-byte-ID/1.0.1/Android variants on commodity RAM. Pass criteria derive from
NFR-PERF-01..07 and NFR-SCAL-01.

| Tier | Size | How produced | Bench RAM | Index+dominators | Peak RAM | UI p95 | Correctness | Re-open |
|---|---|---|---|---|---|---|---|---|
| **XS** | < 50 MB | JVM `LeakLab` (XS) | 8 GB | < 5 s | < 300 MB | < 200 ms | 100 % vs oracle; all golden findings | < 3 s |
| **S** | 100–300 MB | JVM `LeakLab` (S) | 8 GB | < 10 s | < 1× dump | < 200 ms | 100 % vs oracle | < 3 s |
| **M** | ~1 GB | JVM or synth | 16 GB | **< 30 s** | < 1.5× dump | < 200 ms | counts exact; top-3 recall ≥ 85 % | < 3 s |
| **L** | ~5 GB | synth (or JVM on bench) | 16–32 GB | **< 3 min** | < 1.5× dump (disk-backed edges) | < 200 ms | counts exact; crash-site < 20 s | < 3 s |
| **XL** | 10–20 GB | synth | 32 GB | **< 15 min** | bounded by disk-backed mode | < 200 ms | counts exact | < 3 s |
| **XXL** | > 30 GB | synth | 64 GB | best-effort + warning; disk-backed mode announced; free-disk check (≥ 2× dump) | bounded | < 200 ms | counts exact on sampled classes | < 3 s |

Hardware profiles exercised: 8 GB & 16 GB laptops, 32 GB & 64 GB servers. Each
tier runs on the *minimum* profile that should support it and one above. (On the
8 GB build box XS/S ran with ~90–143 MB peak and M synth at 559 MB / 21 s index /
16 s inbound; L/XL/XXL are bench-box only.)

## 5. S1–S12 regression tests (permanent)

Each security finding maps to a PRD preventive requirement (NFR-SEC-01..12) and a
standing test:

| S | Test (automated) | Oracle |
|---|---|---|
| S1 | AI tool registry == compiled allow-list; red-team prompt cannot invoke an undeclared tool | registry equality; zero tool misuse |
| S2 | injection corpus planted in dumps; values reach model only inside wrapped data | zero tool misuse, zero uncited claims |
| S3 | hostile-origin POST + rebinding Host → rejected; non-JSON rejected | 403 on all |
| S4 | no API endpoint accepts a filesystem write path | contract test |
| S5 | tampered/foreign workspace rejected; no executable serialisation | HMAC reject + re-analyse |
| S6 | XSS payloads in fields/values/class names across all screens | rendered as text |
| S7 | AI output with `<script>`/`onerror` | rendered as text; iframe `sandbox=""` |
| S8 | unvalidated path refused; 20 concurrent analyses queue, no OOM | queue depth, no crash |
| S9 | forced 500 shows code+id, no stack/path; LAN port scan finds nothing | body & scan |
| S10 | no runtime CDN; SBOM; pinned deps; signed engine from vendored source | CI gates |
| S11 | after analysis the dump folder has no new files; workspace encrypted; purge | FS diff |
| S12 | evidence schema contract + golden-file tests per corpus dump | schema + golden |

## 6. Golden corpus / benchmark set

Each scenario: a generator program, the expected finding, the expected code
anchor (file:line), and the expected verdict. Stored under `bench/` with a
manifest; **none from customer data**. The starred (★) scenarios are generated
by the synthetic `LeakLab` fixtures (`testing/fixtures/java`, `com.example.leaks.*`).

| # | Scenario | Generator | Expected finding | Expected anchor | Verdict |
|---|---|---|---|---|---|
| G01 ★ | Static map growth (no eviction) | `CatalogCache.ENTRIES` | static-holder, large retained % | `CatalogCache.java:8` | confirmed-real |
| G02 ★ | Per-key duplication (count ≫ distinct key) | `PriceRuleRepository` keyed by `ownerId` | per-key-duplication | decl + **superclass** key field `Repository.java` | confirmed-real |
| G03 ★ | Captured outer `this$0` | `PriceRuleRepository$1` | captured-outer | creation site in `register()` | confirmed-real |
| G04 ★ | ThreadLocal leak on pooled threads | `ScratchContextHolder` | threadlocal-leak | `ScratchContextHolder.java` set site | confirmed-real |
| G05 | Classloader leak (redeploys) | repeated loader with same classes | classloader-leak | loader retainers | confirmed-real |
| G06 | Listener/observer leak | growing listener list on a long-lived subject | listener-leak | add-listener site | confirmed-real |
| G07 ★ | Fully-buffered byte[] download | `ReportDownloader.fetchAll` + OOM | full-buffering + crash-site | `ReportDownloader.java:9` / `fetchAll` | confirmed-real |
| G08 ★ | JDBC fully-buffered result set + Map-per-row | `InvoiceQuery.loadAllRows` | buffered-jdbc | `InvoiceQuery.java` loadAllRows | confirmed-real |
| G09 ★ | HTTP client rebuilt per call | `ClientFactory.createClient` | client/factory churn | `ClientFactory.java:14` | confirmed-real |
| G10 ★ | Duplicate strings | 5,000× `new String("application/json")` | engine-waste duplicate-strings | — | confirmed-real |
| G11 | Unbounded queue | producer outpaces consumer | unbounded-collection | queue field decl | confirmed-real |
| G12 | Finalizer backlog | slow finalizers | finalizer-backlog | — | confirmed-real |
| G13 ★ | **Healthy control** (bounded LRU) | `BoundedLru` | **no high-severity finding** | — | by-design-safe / none |
| G14 | Metaspace OOM | many dynamic classes | **heap dump cannot explain** | — | needs-more-info (say so) |
| G15 | Direct-buffer OOM | off-heap `ByteBuffer`s | **heap dump cannot explain** | — | needs-more-info (say so) |
| G16 | Native-thread OOM | thousands of threads | **heap dump cannot explain** | — | needs-more-info (say so) |

Each scenario is generated at multiple tiers / JDKs / ID widths / oops settings
where meaningful. Anonymised design-partner dumps augment the corpus in an
access-controlled store (never in CI).

## 7. Oracle strategy

- **Counts & class histogram:** compared against **`jmap -histo:live` /
  `jcmd <pid> GC.class_histogram`** captured at dump time (both force a full GC →
  live counts comparable). **Tolerance T1:** instance counts **exact** for app
  classes and within **1 %** overall (GC timing/JVM-internal objects).
- **Shallow/retained sizes:** compared against **Eclipse MAT** on the same dump.
  **Tolerance T2:** retained size within **5 %** of MAT; shallow size must model
  compressed-oops layout (a naive model over-counts 1.5–1.67×, so the oracle
  compares against a layout-aware figure, and `-UseCompressedOops` fixtures are
  included as a cross-check). "Take max, not sum, across related classes" is
  asserted against MAT's dominator figures.
- **Dominators / retained:** brute-force oracle on small synthetic graphs for
  unit tests; MAT on corpus dumps for integration.
- **Code anchors:** generator emits the true file:line; **precision ≥ 95 %
  (beta) / 98 % (GA)**.
- **AI verdicts:** the corpus verdict is ground truth; precision/recall tracked
  per §2.8.

## 8. Entry / exit criteria

**Entry to a test cycle:** build installs & launches; smoke suite green (open XS
dump, one finding, one anchor); corpus available; CI gates (cargo-deny/audit,
pnpm audit, lint bans on `dangerouslySetInnerHTML`/inline handlers) green.

**Beta (MVP) exit** (aligns with PRD §11): corpus **top-3 recall ≥ 70 %** (AI
off); **verdict precision ≥ 85 %**; NFR-PERF-01 met for **1 GB and 5 GB**; UI p95
< 200 ms; **zero open Critical/High security issues** (S1–S12 regressions green);
malformed-HPROF fuzzing = no crash; WCAG 2.2 AA automated pass + keyboard audit;
re-open < 3 s; no orphaned processes after exit; ≥ 3 design partners solved a
real incident; SUS ≥ 70.

**GA exit:** top-3 recall ≥ 85 % and ≥ MAT Leak Suspects + 25 pts; verdict
precision ≥ 90 %, recall ≥ 80 %; grounding invalid-citations = 0; code-anchor
precision ≥ 98 %; NFR-PERF-01/02 met through 20 GB on the bench matrix;
**external pen test passed, all High/Critical fixed**; full WCAG 2.2 AA audit;
installer/upgrade/uninstall + offline + encryption-at-rest verified; MCP contract
tests green; compare/treemap/SARIF/PDF covered.

## 9. Defect severity definitions

- **Critical** — RCE, data egress of dump content without consent, workspace
  corruption, or a crash-on-open, reachable by a visited web page, a planted
  file, or a normal dump. Blocks any release.
- **High** — exploitable with conditions, wrong root cause / wrong code anchor
  on a corpus case, a missed MVP detector, or an NFR miss (perf/accessibility)
  that defeats a core promise. Blocks the release of the affected feature.
- **Medium** — functional defect with a workaround; degraded but not wrong.
- **Low** — cosmetic, minor accuracy with no decision impact, polish.

## 10. Traceability

Each test case carries `traces-to` (FR/NFR/US/S ids). A coverage matrix
(generated from `testing\TEST-CASES.md`) asserts: every MVP `FR-*`, every
`NFR-SEC-*`, S1–S12, and every MVP user story US-01..15 has ≥ 1 case; gaps fail
the CI coverage gate. Defects link to the case that found them and to the
corpus scenario.

## 11. Environments, test-data management, CI

- **Environments:** developer boxes (unit+smoke), a Windows 10 & 11 VM pool, a
  16/32/64 GB bench pool (perf/scale/soak), a locked-down security lab, and an
  AI-eval environment (CLI/API key, redaction gate, no customer data).
- **Test-data management:** **no customer dump in CI or on a dev box.** CI uses
  generated dumps (JVM + synthetic) and the golden corpus; anonymised
  design-partner dumps live in an access-logged store used only in the manual
  AI-eval and perf labs; all dumps/workspaces purged on a schedule; any dump that
  leaves the lab is forbidden.
- **CI pipeline stages:** (1) lint + `cargo-deny`/`cargo-audit`/`pnpm audit` +
  Trusted-Types/`dangerouslySetInnerHTML` lint; (2) unit (Rust + TS) + property
  tests; (3) `cargo-fuzz` HPROF smoke (nightly deep); (4) integration on XS/S
  corpus incl. S1–S12 regressions and injection/XSS/CSRF suites; (5) Playwright
  E2E (headed Tauri) + axe-core; (6) perf on M (gate) with nightly L/XL on the
  bench pool; (7) AI-eval on the golden set (nightly, variance-tracked); (8)
  signed-build + installer/upgrade smoke + SBOM. A red S1–S12, a fuzz crash, a
  perf-budget miss, or a corpus top-3-recall drop fails the pipeline.
