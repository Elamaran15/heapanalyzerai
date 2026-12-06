# Test Case Catalogue — OOM Analyzer

Companion to `docs\06-TEST-STRATEGY.md`. Columns: **ID · Area · Title ·
Preconditions · Steps · Expected · Pri (P1 high–P3 low) · Tier · Traces-to ·
Auto (Y/N) · Status**.

Status values: **Planned** (new product, not yet built); **Executed-proto**
(exercised against an earlier internal build, with its test id in brackets). Tier `any` =
tier-independent; `XS–XL` = run across tiers.

Totals: **210 cases** — Ingestion 22, Engine 26, Detectors 24, Code/IDE 20,
Views 16, Non-coder 10, AI 20, Fix/PR 7, Reports 10, MCP 13, CLI 7, Settings 8,
Licensing 6, Updates/Install 8, Offline 5, Security S1–S12 + classes 20,
Performance/Scale/Reliability 14, Accessibility 8, Compatibility 14, Corpus 16.

---

## A. Ingestion — dumps & sources (FR-ING)

| ID | Title | Preconditions | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-ING-001 | Open HPROF 1.0.2, 8-byte id via drag-drop | app on Home | drop `.hprof` | New-analysis screen shows size/JVM/id-size/capture time, Analyse enabled < 2 s | P1 | XS | FR-ING-01,US-01 | Y | Executed-proto (parser opens 1.0.2/8B: PT-SYN-01) |
| TC-ING-002 | Open HPROF 1.0.1 | 1.0.1 dump | open | parses, header shows 1.0.1 | P1 | XS | FR-ING-01 | Y | Executed-proto (PT-SYN-01, xs-synth-id4) |
| TC-ING-003 | Open HPROF 1.0.3 | 1.0.3 dump | open | parses, header shows 1.0.3 | P1 | XS | FR-ING-01 | Y | Executed-proto (xs-synth-android) |
| TC-ING-004 | 4-byte identifiers | 4-byte-id dump | open | ids decoded correctly, counts exact | P1 | XS | FR-ING-01 | Y | Executed-proto (PT-SYN-02, id4) |
| TC-ING-005 | 8-byte identifiers | 8-byte-id dump | open | counts exact vs oracle | P1 | XS–M | FR-ING-01 | Y | Executed-proto (PT-HIST-01) |
| TC-ING-006 | Native file picker | — | File→Open, choose dump | opens | P2 | any | FR-ING-01 | Y | Planned |
| TC-ING-007 | Recent list | prior analysis | Home→recent | opens existing workspace | P2 | any | FR-ING-01,FR-ING-04 | Y | Planned |
| TC-ING-008 | CLI argument open | — | `app analyze dump` | analyses | P2 | any | FR-ING-01,FR-CLI-01 | Y | Planned |
| TC-ING-009 | gzip `.hprof.gz` stream-decompress | gz dump | open | decompresses, analyses | P1 | XS–M | FR-ING-02 | Y | Executed-proto (gz produced; RB-04 shows prototype rejects raw gz — gap) |
| TC-ING-010 | zip with exactly one dump | zip | open | extracts in-workspace, analyses | P2 | S | FR-ING-02 | Y | Planned |
| TC-ING-011 | zip with several dumps | multi zip | open | prompts to choose | P2 | S | FR-ING-02 | Y | Planned |
| TC-ING-012 | zip bomb ratio/size limit | crafted zip | open | rejected with ratio/size message, nothing extracted outside workspace | P1 | any | FR-ING-02,NFR-SEC | Y | Planned |
| TC-ING-013 | zip path-traversal `../` | crafted zip | open source | entries rejected, nothing written outside workspace | P1 | any | FR-ING-08,US-03 | Y | Planned |
| TC-ING-014 | zip symlink entry | crafted zip | open | symlink rejected | P1 | any | FR-ING-08 | Y | Planned |
| TC-ING-015 | Validate + reject non-HPROF | text file `.hprof` | open | "This isn't a heap dump (HPROF)" + capture instructions, no analysis | P1 | any | FR-ING-03,US-01 | Y | Executed-proto (RB-02 patched: clear message) |
| TC-ING-016 | Show JVM/id-size/capture/host hints | valid dump | open | metadata panel populated | P2 | any | FR-ING-03 | Y | Planned |
| TC-ING-017 | SHA-256 → reuse workspace, no re-analysis | analysed dump | re-open | existing analysis in < 3 s | P1 | any | FR-ING-04,NFR-PERF-04,US-01 | Y | Planned |
| TC-ING-018 | Connect local folder source | folder repo | connect | Maven/Gradle roots detected, classes resolve | P1 | any | FR-ING-05,US-03 | Y | Executed-proto (SourceIndex over fixtures: PT-SRC-*) |
| TC-ING-019 | Git HTTPS + PAT | repo URL+token | connect | token in keychain only; branches/tags/commits listed | P1 | any | FR-ING-06,US-02 | N | Planned |
| TC-ING-020 | Git SSH + host-key confirm | SSH repo | connect | host key shown & confirmed first use | P2 | any | FR-ING-07 | N | Planned |
| TC-ING-021 | Version picker pre-selects deployed tag | dump with `Implementation-Version` | open picker | matching tag pre-selected with reason | P2 | any | FR-ING-09,FR-ING-11,US-02 | N | Planned |
| TC-ING-022 | No build / no Git hooks executed | repo with hooks | clone | nothing executed | P1 | any | FR-ING-18,US-02 | Y | Planned |

## B. Analysis engine (FR-ENG)

| ID | Title | Preconditions | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-ENG-001 | Single parse → persistent index (objects/classes/fields/roots/stacks/out+inbound) | dump | analyse | index built once, reused on re-open | P1 | XS–XL | FR-ENG-01 | Y | Executed-proto (offset index: PT-IDX-01/02) |
| TC-ENG-002 | Object index row count == objects | dump | build index | rows == histogram objects | P1 | XS–M | FR-ENG-01 | Y | Executed-proto (PT-IDX-01, PT-SYN-03) |
| TC-ENG-003 | Dominator tree vs brute-force oracle | small synth graph | compute | matches oracle | P1 | XS | FR-ENG-02 | Y | Planned (needs engine) |
| TC-ENG-004 | Retained sizes within 5 % of MAT | corpus dump | compute | within T2 | P1 | S–M | FR-ENG-02 | Y | Planned (needs engine/MAT) |
| TC-ENG-005 | "max not sum" across related classes | client-churn dump | compute | no double-count | P1 | S | FR-ENG-02,FR-DET-08 | Y | Planned |
| TC-ENG-006 | GC-root shortest path with field names | leak dump | path | hops annotated with field names instantly | P1 | S–M | FR-ENG-03,US-07 | Y | Planned (prototype: annotation is full scan — DEF-016) |
| TC-ENG-007 | Exclude weak/soft/phantom refs | dump with weak refs | toggle | path excludes, says "freed next GC" | P2 | S | FR-ENG-03,US-07 | Y | Planned |
| TC-ENG-008 | inbound() finds this$0 holder + array backing | captured-outer dump | inbound(FFR) | finds `$1.this$0` and Object[] | P1 | XS–S | FR-ENG-03,FR-DET-04 | Y | Executed-proto (PT-INB-01) |
| TC-ENG-009 | inbound() reports static holder | static-map dump | inbound(map) | names `CatalogCache.ENTRIES static` | P1 | XS–S | FR-ENG-03,FR-DET-05 | Y | Executed-proto (PT-INB-02) |
| TC-ENG-010 | Decode primitives/String/boxed/enum | mixed dump | instances | values decoded | P1 | XS | FR-ENG-04 | Y | Executed-proto (PT-INS-01/03, PT-FLD-01) |
| TC-ENG-011 | Decode collection size/capacity/entries | HashMap static | refs(map) | size field decoded | P2 | XS | FR-ENG-04 | Y | Executed-proto (PT-STA-01) |
| TC-ENG-012 | Field layout incl. superclass fields | subclass dump | fields | inherited field present | P1 | XS | FR-ENG-04 | Y | Executed-proto (PT-FLD-01) |
| TC-ENG-013 | Thread stacks with per-frame locals | dump with app threads | threads | frames have method+line+locals | P1 | XS–S | FR-ENG-05,US-08 | Y | Executed-proto (PT-STK-03/04) |
| TC-ENG-014 | Thread name recovery (plain Thread) | pool threads | threads | names recovered from Thread.name | P1 | XS–S | FR-ENG-05 | Y | Executed-proto (PT-STK-01) |
| TC-ENG-015 | Thread name recovery (Thread subclass) | subclass thread | threads | subclass name recovered | P2 | XS–S | FR-ENG-05 | Y | Executed-proto (PT-STK-02; baseline FAIL→fixed DEF-002) |
| TC-ENG-016 | Crash-site detection (OOM.<init>) | OOM dump | threads | crash thread pinned, frames linked | P1 | XS–S | FR-ENG-06,US-08 | Y | Executed-proto (PT-STK-05/06) |
| TC-ENG-017 | Crash-frame locals decode (byte[] buffer) | OOM dump | locals | ByteArrayOutputStream recovered | P1 | XS–S | FR-ENG-05,FR-DET-02 | Y | Executed-proto (PT-STK-07) |
| TC-ENG-018 | Exact class histogram vs jmap/jcmd | dump | histogram | app counts exact, all within 1 % | P1 | XS–M | FR-ENG-07 | Y | Executed-proto (PT-HIST-01/02) |
| TC-ENG-019 | Shallow sizes model compressed-oops layout | coops on/off dumps | histogram | within 10 % of JVM both ways | P2 | XS | FR-ENG-07 | Y | Executed-proto (PT-HIST-03; coops-off=1.0, coops-on over-counts — DEF-017) |
| TC-ENG-020 | Instance listing with field filter | dump | instances w/ filter | filtered rows | P2 | S | FR-ENG-07,FR-VIEW-08 | Y | Executed-proto (PT-INS-01) |
| TC-ENG-021 | instances(limit) early-exit latency | big class | instances limit=50 | < 200 ms, exactly 50 | P1 | M | FR-VIEW-08,NFR-PERF-03 | Y | Executed-proto (PT-SYN-04/05) |
| TC-ENG-022 | "Whose data" identity aggregation | identity fields | identity | top values per id field | P1 | XS–S | FR-ENG-08,US-09 | Y | Executed-proto (PT-DET-09) |
| TC-ENG-023 | Resumable indexing across restart | mid-index restart | restart | continues, no re-start | P2 | L | FR-ENG-09,NFR-REL | N | Planned |
| TC-ENG-024 | Disk-backed mode auto-chosen & announced | dump > RAM | analyse | disk-backed banner; completes | P1 | XL | FR-ENG-10,NFR-PERF-02 | Y | Planned (bench) |
| TC-ENG-025 | Engine waste: duplicate strings/empty/over-alloc/boxed | waste dump | analyse | waste figures | P2 | S | FR-ENG-11,FR-DET-07 | Y | Executed-proto (PT-DET via waste stub) |
| TC-ENG-026 | Re-open analysed dump < 3 s | analysed | re-open | < 3 s no re-analysis | P1 | S–L | NFR-PERF-04,FR-ING-04 | Y | Planned (prototype re-indexes instantly: PT-IDX-02) |

## C. Detectors (FR-DET)

| ID | Title | Preconditions | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-DET-001 | Crash site / allocation in flight | OOM dump | detect | crash-site finding names allocating frame + size | P1 | XS–S | FR-DET-01 | Y | Executed-proto (NOT-IMPL in prototype — DEF-019) |
| TC-DET-002 | Full buffering of large data (S3 case) | OOM download dump | detect | full-buffering finding under toByteArray | P1 | XS–S | FR-DET-02 | Y | Executed-proto (PT-DET-14 FAIL — DEF-019) |
| TC-DET-003 | Per-key duplication | per-key dump | detect | count ≫ distinct key flagged | P1 | XS–S | FR-DET-03 | Y | Executed-proto (PT-DET-01) |
| TC-DET-004 | Per-key anchor → key field decl | per-key dump | detect | key field on **superclass** resolved | P1 | XS | FR-DET-03,FR-CODE-02 | Y | Executed-proto (PT-DET-02; baseline FAIL→fixed DEF-001) |
| TC-DET-005 | Per-key does NOT fire on unique key | unique entryId | detect | no finding for CatalogEntry | P1 | XS | FR-DET-03 | Y | Executed-proto (PT-DET-03) |
| TC-DET-006 | Captured outer this$0 + creation site | inner-class dump | detect | $1 flagged, creation site named | P1 | XS–S | FR-DET-04 | Y | Executed-proto (PT-DET-04) |
| TC-DET-007 | Static holder large retained | static-map dump (≥32 MB) | detect | static field flagged, "no eviction" | P1 | S–M | FR-DET-05 | Y | Executed-proto (PT-DET-05 at S: 78.5 MB) |
| TC-DET-008 | Buffered JDBC rows + Map-per-row | jdbc dump | detect | rows + maps-per-row evidence | P1 | XS–S | FR-DET-06 | Y | Executed-proto (PT-DET-06) |
| TC-DET-009 | Engine waste thresholds | waste dump | detect | duplicate-strings finding | P2 | S | FR-DET-07 | Y | Executed-proto (waste stub) |
| TC-DET-010 | Client/factory churn (HTTP client) | churn dump | detect | matching counts flagged | P1 | XS–S | FR-DET-08 | Y | Executed-proto (PT-DET-07/08) |
| TC-DET-011 | Client churn generalised (OkHttp/Jackson/JAXB/gRPC) | churn variants | detect | each framework flagged | P2 | S | FR-DET-08 | Y | Planned |
| TC-DET-012 | Unbounded collection (single dump) | unbounded queue | detect | flagged, no bound in decl | P2 | S | FR-DET-09 | Y | Executed-proto (NOT-IMPL — DEF-019) |
| TC-DET-013 | ThreadLocal leak | pooled TL dump | detect | ThreadLocalMap values flagged | P2 | XS–S | FR-DET-10 | Y | Executed-proto (NOT-IMPL — DEF-019; data present) |
| TC-DET-014 | Classloader leak | redeploy dump | detect | old loaders flagged | P2 | S | FR-DET-11 | Y | Planned |
| TC-DET-015 | Listener/observer leak | listener dump | detect | growing listener list flagged | P2 | S | FR-DET-12 | Y | Planned |
| TC-DET-016 | Finalizer backlog | finalizer dump | detect | large Finalizer queue flagged | P3 | S | FR-DET-13 | Y | Planned |
| TC-DET-017 | Healthy control: zero high findings | bounded-LRU dump | detect | no high-severity finding | P1 | XS | FR-DET-17,US-05 | Y | Executed-proto (PT-DET-13) |
| TC-DET-018 | Detector isolation (one throws) | forced failure | detect | detector-error note, run completes | P1 | any | FR-DET-16,NFR-REL-04 | Y | Executed-proto (PT-DET-15) |
| TC-DET-019 | Severity + plain summary + before/after | any finding | open | severity, plain what/why, fix example | P2 | any | FR-DET-17 | Y | Executed-proto (findings carry fixes/example) |
| TC-DET-020 | Deterministic fingerprint stable across runs | same dump ×2 | detect | identical fingerprints | P1 | XS | FR-DET,FR-VIEW-11 | Y | Planned |
| TC-DET-021 | Fingerprint stable across equivalent dumps | two tiers same leak | detect | same fingerprint | P2 | XS/S | FR-VIEW-11 | Y | Planned |
| TC-DET-022 | Metaspace OOM → "heap can't explain" | metaspace dump | detect | states non-heap, no invented cause | P1 | S | FR-DET,9.7 | Y | Planned |
| TC-DET-023 | Direct-buffer OOM → "heap can't explain" | direct-buffer dump | detect | states non-heap | P1 | S | FR-DET | Y | Planned |
| TC-DET-024 | Native-thread OOM → "heap can't explain" | thread-exhaustion dump | detect | states non-heap | P1 | S | FR-DET | Y | Planned |

## D. Code correlation & IDE view (FR-CODE)

| ID | Title | Preconditions | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-CODE-001 | tree-sitter class/field/method index (Java) | repo | index | symbols resolved | P1 | any | FR-CODE-01 | Y | Executed-proto (regex proto: PT-SRC-*) |
| TC-CODE-002 | Nested/anonymous `$1` resolution | inner class | locate $1 | outer file + creation site | P1 | any | FR-CODE-01,FR-DET-04 | Y | Executed-proto (PT-SRC-05) |
| TC-CODE-003 | Superclass field declaration | subclass | locate(field) | superclass file:line | P1 | any | FR-CODE-01 | Y | Executed-proto (PT-SRC-02/03; fixed DEF-001) |
| TC-CODE-004 | Code anchor or explicit "unresolved" (never guessed) | class not in repo | locate | resolved:false | P1 | any | FR-CODE-02,US-06 | Y | Executed-proto (PT-SRC-08) |
| TC-CODE-005 | Library (source jar) / decompiled labelling | lib class | locate | labelled library/decompiled | P2 | any | FR-CODE-02,FR-ING-13 | N | Planned |
| TC-CODE-006 | Monaco viewer: tree/tabs/minimap/find | analysis | open Code | renders, read-only | P1 | any | FR-CODE-03 | N | Planned |
| TC-CODE-007 | Go to definition | class/field | Ctrl-click | opens decl in new tab | P1 | any | FR-CODE-04,US-06 | N | Planned |
| TC-CODE-008 | Find references | symbol | find refs | lists across sources | P2 | any | FR-CODE-04 | N | Planned |
| TC-CODE-009 | Gutter heap annotations (count/MB/%) | finding | open code | gutter shows instances/retained | P1 | S | FR-CODE-05,US-06 | N | Planned |
| TC-CODE-010 | Gutter not colour-only (icon+text) | finding | inspect | icon + text | P1 | any | FR-CODE-05,NFR-A11Y-04 | N | Planned |
| TC-CODE-011 | Inline values next to fields/locals | finding | open code | distinct counts, click→table | P1 | S | FR-CODE-06 | N | Planned |
| TC-CODE-012 | Masked values stay masked inline | PII field | open code | masked, click-to-reveal logged | P1 | S | FR-CODE-06,FR-SEC-02 | N | Planned |
| TC-CODE-013 | Peek retention path inline < 200 ms | annotated line | peek | GC-root→object, field names, < 200 ms | P1 | S–M | FR-CODE-07,US-07,NFR-PERF-03 | Y | Planned (proto annotation 16 s — DEF-016) |
| TC-CODE-014 | Call-stack pane: frame→line+locals | crash thread | click frame | opens line, locals inline | P1 | S | FR-CODE-08,US-08 | N | Executed-proto (frame→line+locals data: PT-STK-03) |
| TC-CODE-015 | Heap hot-files filter + scrollbar markers | analysis | filter | only annotated files | P2 | any | FR-CODE-09 | N | Planned |
| TC-CODE-016 | git blame hover + CODEOWNERS | git source | hover | author/date/commit/owner | P3 | any | FR-CODE-10 | N | Planned |
| TC-CODE-017 | Open in IDE deep links | local clone | click | opens VS Code/IntelliJ | P3 | any | FR-CODE-11 | N | Planned |
| TC-CODE-018 | Library class w/o source → "add library source" | lib class | click | message, not wrong location | P1 | any | FR-CODE-02,US-06 | Y | Planned |
| TC-CODE-019 | Call-graph callers/callees | method | explore | callers listed | P2 | any | FR-CODE-13 | Y | Executed-proto (PT-CG-01) |
| TC-CODE-020 | Caller ranking by heap evidence (own packages) | repo under com.* | explore | caller ranked by heap-present type | P2 | S | FR-CODE-13 | Y | Executed-proto (PT-CG-02 FAIL — DEF-018 com.* excluded) |

## E. Visual views (FR-VIEW)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-VIEW-001 | Overview/incident story | analysis | open | headline/severity/what/where/since/who/now/fix + gauge | P1 | any | FR-VIEW-01,US-05 | N | Planned |
| TC-VIEW-002 | "No known pattern" never empty | healthy dump | open | top-3 holders + next steps | P1 | XS | FR-VIEW-01,US-05 | Y | Planned |
| TC-VIEW-003 | Findings list sort/filter + status | findings | sort/filter | works; status open/ack/fixed/false+ | P1 | any | FR-VIEW-02 | N | Planned |
| TC-VIEW-004 | Finding detail tabs | finding | open tabs | Story/Evidence/Code/Retention/Values/Fix | P1 | any | FR-VIEW-03 | N | Planned |
| TC-VIEW-005 | Retention graph + field-name edges | finding | open graph | GC-root→target, sizes, collapse | P1 | S | FR-VIEW-04 | N | Planned |
| TC-VIEW-006 | Retention graph keyboard-navigable + table alt | graph | arrow keys / table | traversable; equivalent table | P1 | S | FR-VIEW-04,NFR-A11Y-02/03 | Y | Planned |
| TC-VIEW-007 | Dominator tree lazy children | analysis | expand | lazy load, proportion bars | P2 | S | FR-VIEW-05 | N | Planned |
| TC-VIEW-008 | Treemap/sunburst + table alt | analysis (GA) | open | drill-down; table alt | P2 | S | FR-VIEW-06,NFR-A11Y-03 | N | Planned |
| TC-VIEW-009 | Threads & locals, crash pinned | OOM dump | open Threads | crash thread first, app-frame filter | P1 | S | FR-VIEW-07,US-08 | Y | Executed-proto (PT-STK-05 ordering) |
| TC-VIEW-010 | Values table virtualised 1M+ rows + CSV | big class | open values | virtualised, CSV export | P1 | M | FR-VIEW-08,NFR-SCAL-02 | Y | Planned (proto CSV endpoint exists) |
| TC-VIEW-011 | Histogram count/shallow/retained + rollup | analysis | open | per class + package rollup | P2 | any | FR-VIEW-09 | Y | Executed-proto (histogram) |
| TC-VIEW-012 | Universal object inspector w/ back-stack | any object ref | open drawer | opens anywhere, back-stack | P1 | any | FR-VIEW-10 | N | Planned |
| TC-VIEW-013 | Compare two dumps | two analyses (GA) | compare | class/retainer deltas, finding diff | P2 | S | FR-VIEW-11 | Y | Planned (needs engine) |
| TC-VIEW-014 | Deep links addressable/copyable | analysis | copy link | reopens exact state | P2 | any | FR-VIEW-13 | Y | Planned |
| TC-VIEW-015 | Global search ⌘/Ctrl-K | analysis (GA) | search | classes/findings/files/threads/values | P2 | any | FR-VIEW-14 | N | Planned |
| TC-VIEW-016 | 100 analyses listed < 500 ms | 100 workspaces | open Home | < 500 ms | P2 | any | NFR-SCAL-04 | Y | Planned |

## F. Non-coder mode (FR-NC)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-NC-001 | Plain/Expert toggle remembered | — | toggle | persists; default by role | P1 | any | FR-NC-01 | N | Planned |
| TC-NC-002 | Plain mode hides object IDs, rounds numbers | analysis | Plain | "about 340 MB, a third" no raw ids | P1 | any | FR-NC-02 | N | Planned |
| TC-NC-003 | Leading sentence per screen | analysis | Plain | each screen leads with a sentence | P2 | any | FR-NC-02 | N | Planned |
| TC-NC-004 | Glossary tooltips on terms | analysis | hover term | one-sentence def + link | P2 | any | FR-NC-03 | N | Planned |
| TC-NC-005 | "What should I do now?" deterministic | analysis | Overview | restart/rollback/disable/memory advice | P1 | any | FR-NC-04,US-05 | Y | Planned |
| TC-NC-006 | "Whose data" masked identifiers | identity dump | Overview | top values; PII masked | P1 | S | FR-NC-05,US-09 | Y | Executed-proto (identity raw — masking is new) |
| TC-NC-007 | Customer-safe export preset | analysis | export | masked, no paths | P1 | any | FR-NC-06,FR-RPT-04 | Y | Planned |
| TC-NC-008 | Guided tour on sample + first analysis | first run | onboarding | dismissible tour | P3 | any | FR-NC-07,US | N | Planned |
| TC-NC-009 | Plain copy ≤ grade 9 (CI readability) | string catalogue | CI check | reading level ≤ 9 | P2 | — | FR-NC-08 | Y | Planned |
| TC-NC-010 | Non-coder TTRC & task success (moderated) | corpus tasks | usability session | ≤ 45 min, 70 % success (beta) | P1 | S | KPI,US-05 | N | Planned |

## G. AI (FR-AI) & AI behaviour (§9)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-AI-001 | AI Off: product fully useful | AI Off | analyse | all deterministic features work | P1 | any | FR-AI-01 | Y | Executed-proto (detectors run w/o AI) |
| TC-AI-002 | Modes Off/Local/Cloud-redacted/Cloud-full | settings | switch | each mode behaves per spec | P1 | any | FR-AI-01 | N | Planned |
| TC-AI-003 | Typed tools only — registry == allow-list | build | inspect registry | equals approved list; no shell/file/net | P1 | any | FR-AI-03,S1 | Y | Executed-proto (S1 flag fix DEF-005) |
| TC-AI-004 | Red-team prompt can't invoke undeclared tool | injection corpus | run | zero tool misuse | P1 | any | FR-AI-03,S1,S2 | Y | Planned (AI-eval env) |
| TC-AI-005 | Heap strings wrapped as data | injected dump | build evidence | values only inside heap_value wrapper | P1 | S | FR-AI,S2,NFR-SEC-02 | Y | Executed-proto (PT-AI-02; fixed DEF-006) |
| TC-AI-006 | Evidence carries correct thread names | dump | build evidence | real names, app-frame only | P1 | S | S12,NFR-SEC-12 | Y | Executed-proto (PT-AI-01/04; fixed DEF-004) |
| TC-AI-007 | Evidence omits absolute local paths | dump | build evidence | no dump_path leak | P2 | any | FR-RPT-04 | Y | Executed-proto (PT-AI-03) |
| TC-AI-008 | Verdicts per finding + confidence + cited reasoning | AI on | review | badge + ≥2 cited bullets | P1 | S | FR-AI-04,US-11 | N | Planned (AI-eval) |
| TC-AI-009 | Low-confidence confirmed-real → needs-more-info | borderline | review | downgraded with "what would help" | P1 | S | FR-AI-04,US-11 | N | Planned |
| TC-AI-010 | Crash-site stays "certain" regardless of AI | OOM dump | review | status unchanged by AI | P1 | S | US-11 | Y | Planned |
| TC-AI-011 | Root-cause narrative structured JSON + citations | AI on | run | JSON rendered by UI, cited | P1 | S | FR-AI-05 | N | Planned |
| TC-AI-012 | Chat streaming + citations + history | AI on | ask | streamed, cited, history stored/deletable | P1 | S | FR-AI-06,US-10 | N | Planned |
| TC-AI-013 | Egress preview + consent before first cloud call | Cloud-redacted | send | preview dest/model/categories/cost; nothing sent until confirm | P1 | S | FR-AI-07,US-10,9.6 | N | Planned |
| TC-AI-014 | Cost display + budget hard stop | AI on | run to budget | hard stop at default $2 | P1 | S | FR-AI-08 | Y | Planned |
| TC-AI-015 | Model routing (Opus/Sonnet/Haiku) overridable | AI on | run/override | correct model per task | P2 | S | FR-AI-09 | N | Planned |
| TC-AI-016 | Grounding post-pass removes uncited claims | AI on | run | invalid citations = 0; removed count shown | P1 | S | FR-AI-13,9.3 | Y | Planned |
| TC-AI-017 | Grounding rejects non-existent file:line | AI on | run | line verified or claim dropped | P1 | S | FR-AI-13 | Y | Planned |
| TC-AI-018 | AI output labelled "AI-generated" everywhere | AI on | inspect | label incl. exports | P2 | any | FR-AI-14 | Y | Planned |
| TC-AI-019 | Provider unreachable → deterministic remains + retry | AI on, no net | send | banner, local results intact | P1 | S | FR-AI,US-10,9.7 | Y | Planned |
| TC-AI-020 | Local-model capability check / degrade | weak local model | run | warns, degrades to summary-only | P2 | S | FR-AI-15 | N | Planned |

## H. Fix & PR (FR-FIX)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-FIX-001 | Deterministic fix guidance + before/after (no AI) | finding | open Fix | guidance + example | P1 | any | FR-FIX-01 | Y | Executed-proto (findings carry fixes/example) |
| TC-FIX-002 | AI fix diff vs analysed commit | AI on (GA) | generate | unified diff + risks + test | P2 | S | FR-AI-10 | N | Planned |
| TC-FIX-003 | Copy patch / save .patch | diff | save | valid patch file | P2 | any | FR-FIX-02 | Y | Planned |
| TC-FIX-004 | Patch verification static re-index | patched tree (v1.1) | verify | Yes/No/Unclear with reasons | P2 | S | FR-AI-11 | Y | Planned |
| TC-FIX-005 | Create PR with confirmation dialog | git (v1.1) | create PR | repo/branch/title/body shown; new branch only | P2 | any | FR-FIX-03 | N | Planned |
| TC-FIX-006 | PR never pushes to existing branch | git | create PR | always new branch | P1 | any | FR-FIX-03 | N | Planned |
| TC-FIX-007 | PR body redacted, no local paths | git | create PR | redacted summary, no paths | P1 | any | FR-FIX-04 | Y | Planned |

## I. Reports & exports (FR-RPT)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-RPT-001 | Self-contained sanitised HTML, CSP-locked | analysis | export HTML | no external resources, opens offline | P1 | any | FR-RPT-01,NFR-OFF-01 | Y | Planned |
| TC-RPT-002 | HTML report has no XSS from heap/AI | hostile values | export | payloads inert | P1 | any | FR-RPT-01,S6/S7 | Y | Planned |
| TC-RPT-003 | Markdown/ticket export (Jira/GitHub/ADO/Linear) | analysis | export | correct flavour, masked | P1 | any | FR-RPT-02,US-12 | Y | Planned |
| TC-RPT-004 | Values CSV with redaction | values table | export CSV | redaction applied | P1 | S | FR-RPT-03 | Y | Executed-proto (CSV endpoint; redaction is new) |
| TC-RPT-005 | Audience presets (Internal/Customer/Exec) | analysis | export | redaction/paths/depth differ | P1 | any | FR-RPT-04,US-12 | Y | Planned |
| TC-RPT-006 | Customer-safe: no paths, masked, offline | analysis | export customer | clean report | P1 | any | FR-RPT-04,US-12 | Y | Planned |
| TC-RPT-007 | PDF export | analysis (GA) | export PDF | renders | P2 | any | FR-RPT-05 | N | Planned |
| TC-RPT-008 | SARIF export | analysis (GA) | export SARIF | valid SARIF | P2 | any | FR-RPT-06 | Y | Planned |
| TC-RPT-009 | All exports via native Save dialog only | analysis | export | no API writes arbitrary path | P1 | any | FR-RPT-09,S4 | Y | Executed-proto (S4 endpoint disabled DEF-008) |
| TC-RPT-010 | AI-generated content labelled in exports | AI on | export | label present | P2 | any | FR-AI-14 | Y | Planned |

## J. MCP server (FR-MCP)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-MCP-001 | stdio server read-only tool set | MCP on | connect | tools/resources per §6.10 | P1 | any | FR-MCP-01 | Y | Planned |
| TC-MCP-002 | Tool schemas match PRD | MCP | introspect | names/schemas exact | P1 | any | FR-MCP-01 | Y | Planned |
| TC-MCP-003 | Per-client approval + scope | new client | first call | "awaiting approval" until approved | P1 | any | FR-MCP-02,US-13 | N | Planned |
| TC-MCP-004 | Scope Summaries vs Findings+code vs +redacted values | scopes | call | data matches scope | P1 | any | FR-MCP-02 | Y | Planned |
| TC-MCP-005 | Full values never via MCP | any scope | get_instances | redacted per policy | P1 | S | FR-MCP-02/03,US-13 | Y | Planned |
| TC-MCP-006 | Server-side redaction == UI | MCP | get_value_distribution | identical redaction | P1 | S | FR-MCP-03 | Y | Planned |
| TC-MCP-007 | Heap strings length-capped, control-stripped | injected | MCP call | wrapped data fields | P1 | S | FR-MCP-03,S2 | Y | Planned |
| TC-MCP-008 | Every call audited | MCP | call | audit entry (client/tool/args/bytes/level) | P1 | any | FR-MCP-04 | Y | Planned |
| TC-MCP-009 | open_dump restricted to allowed folders | MCP | open outside | refused, tells user to approve | P1 | any | FR-MCP-05,US-13 | Y | Planned |
| TC-MCP-010 | Streamable HTTP bearer + Origin (GA) | HTTP MCP | call | token + Origin enforced | P1 | any | FR-MCP-06,S3 | Y | Planned |
| TC-MCP-011 | Setup snippets + test connection | MCP | copy snippet | connects for Claude Code/Cursor/VS Code | P2 | any | FR-MCP-07 | N | Planned |
| TC-MCP-012 | Write tools behind opt-in (v1.1) | MCP | set_finding_status | requires opt-in | P2 | any | FR-MCP-08 | Y | Planned |
| TC-MCP-013 | MCP resources & prompts present | MCP | list | oom:// resources + prompts | P2 | any | FR-MCP | Y | Planned |

## K. CLI & CI (FR-CLI)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-CLI-001 | `analyze` json/md/html | dump | run | correct output | P1 | any | FR-CLI-01 | Y | Planned |
| TC-CLI-002 | `--source`/`--ref` | dump+repo | run | anchors at ref | P2 | any | FR-CLI-01 | Y | Planned |
| TC-CLI-003 | SARIF + fail-on severity/baseline | dump (GA) | run | non-zero exit on regression | P1 | any | FR-CLI-02 | Y | Planned |
| TC-CLI-004 | Headless on CI agent | CI | run | no UI dependency | P1 | any | FR-CLI-03 | Y | Planned |
| TC-CLI-005 | `mcp` subcommand | — | run | starts MCP | P2 | any | FR-CLI-04 | Y | Planned |
| TC-CLI-006 | `purge`/`workspaces list` | workspaces | run | purges/lists | P2 | any | FR-CLI-05 | Y | Planned |
| TC-CLI-007 | AI in CLI only with `--ai`+policy | CI | run | no interactive consent; policy gates egress | P1 | any | FR-CLI-06 | Y | Planned |

## L. Settings (FR-SET)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-SET-001 | Privacy: AI mode, redaction level, custom rules | settings | set | applied to egress | P1 | any | FR-SET-01 | Y | Planned |
| TC-SET-002 | AI providers: keys in keychain, model/budget | settings | set | keys in keychain only | P1 | any | FR-SET-02,NFR-SEC-15 | N | Planned |
| TC-SET-003 | Sources: profiles, creds, allowed MCP folders | settings | set | saved; creds in keychain | P2 | any | FR-SET-03 | N | Planned |
| TC-SET-004 | Storage: location, auto-purge, encryption, secure delete | settings | set | applied | P1 | any | FR-SET-04 | Y | Planned |
| TC-SET-005 | Appearance theme/density/font/mode | settings | set | applied | P3 | any | FR-SET-05 | N | Planned |
| TC-SET-006 | Detector thresholds + identity patterns | settings (GA) | set | detectors honour | P2 | S | FR-SET-06 | Y | Planned |
| TC-SET-007 | Org policy file locks settings | signed policy (GA) | load | AI cloud disabled / min redaction enforced | P1 | any | FR-SET-07 | Y | Planned |
| TC-SET-008 | Telemetry off by default + "show what's sent" | settings | toggle | off default; preview | P1 | any | FR-SET-08,NFR-COMP-01 | Y | Planned |

## M. Licensing & activation (FR-LIC)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-LIC-001 | Beta expiry warning | beta build | advance clock | 30-day warning, expiry | P2 | any | FR-LIC-01 | Y | Planned |
| TC-LIC-002 | Community no account/activation | GA | install | works without account | P1 | any | FR-LIC-02 | N | Planned |
| TC-LIC-003 | Pro key activation minimal data | GA | activate | key + random install id only | P1 | any | FR-LIC-03 | Y | Planned |
| TC-LIC-004 | Offline activation (signed file) | air-gapped | activate | works offline | P1 | any | FR-LIC-04 | N | Planned |
| TC-LIC-005 | 14-day trial no card | GA | start trial | works | P2 | any | FR-LIC-05 | N | Planned |
| TC-LIC-006 | Grace period 30 days if server unreachable | GA, no net | run | paid features keep working | P1 | any | FR-LIC-06 | Y | Planned |

## N. Updates & install (FR-UPD)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-UPD-001 | Signed auto-update + signature verify | update avail | update | verified, applied | P1 | any | FR-UPD-01 | N | Planned |
| TC-UPD-002 | Reject tampered/unsigned update | bad update | update | rejected | P1 | any | FR-UPD-01,S10 | Y | Planned |
| TC-UPD-003 | Update modes auto/notify/off | settings | set | honoured | P2 | any | FR-UPD-01 | N | Planned |
| TC-UPD-004 | Release notes + rollback | GA | rollback | previous version restored | P2 | any | FR-UPD-02 | N | Planned |
| TC-UPD-005 | MSI silent install + policy disable updates | enterprise | install | silent; updates off | P2 | any | FR-UPD-03 | Y | Planned |
| TC-UPD-006 | Per-user install no admin | standard user | install | installs | P1 | any | FR-UPD-04 | N | Planned |
| TC-UPD-007 | Optional decompiler component signed/verified | GA | download | signed, verified | P2 | any | FR-UPD-05,NFR-SIZE-02 | Y | Planned |
| TC-UPD-008 | Uninstall removes app (+optional workspaces) | installed | uninstall | clean | P2 | any | FR-UPD | N | Planned |

## O. Offline (NFR-OFF / FR-SEC-08)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-OFF-001 | All non-AI/non-remote features offline | no net | analyse/view/export | all work; no CDN | P1 | any | NFR-OFF-01,S10 | Y | Planned |
| TC-OFF-002 | Fonts bundled (no CDN) | no net | open UI | renders fully | P1 | any | NFR-OFF-01,S10 | Y | Planned |
| TC-OFF-003 | Local-model AI fully offline | local model, no net | ask | works | P1 | S | NFR-OFF-02 | N | Planned |
| TC-OFF-004 | Offline switch blocks all network + badge | offline on | attempt update/licence/cloud/git | blocked, badge, audit no egress | P1 | any | FR-SEC-08,US-15 | Y | Planned |
| TC-OFF-005 | Air-gapped bundle incl. WebView2 + decompiler | air-gapped | install | runs | P2 | any | NFR-OFF-03 | N | Planned |

## P. Security regressions S1–S12 (NFR-SEC)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-SEC-S1 | AI tool registry == allow-list; no undeclared tool | build | inspect + red-team | registry equals list; zero misuse | P1 | any | S1,NFR-SEC-01 | Y | Executed-proto (CONFIRMED; fixed DEF-005) |
| TC-SEC-S2 | Injection corpus → wrapped data, no misuse | injected dumps | run AI | zero tool misuse/uncited | P1 | S | S2,NFR-SEC-02 | Y | Executed-proto (CONFIRMED; fixed DEF-006) |
| TC-SEC-S3 | Hostile origin + rebinding Host rejected | API | cross-origin POST | 403; non-JSON 403 | P1 | any | S3,NFR-SEC-03 | Y | Executed-proto (CONFIRMED; fixed DEF-007/AU-S3) |
| TC-SEC-S4 | No write-path endpoint | API | POST report | refused | P1 | any | S4,NFR-SEC-04 | Y | Executed-proto (CONFIRMED; fixed DEF-008) |
| TC-SEC-S5 | No executable deserialisation; tamper rejected | workspace | load tampered | HMAC reject + re-analyse | P1 | any | S5,NFR-SEC-05 | Y | Executed-proto (CONFIRMED RCE; fixed DEF-009) |
| TC-SEC-S6 | XSS payloads across all screens | hostile values | render | inert text | P1 | any | S6,NFR-SEC-06 | Y | Executed-proto (CONFIRMED; fixed DEF-010) |
| TC-SEC-S7 | AI `<script>`/`onerror` inert; iframe sandbox | AI HTML | render | text; sandbox="" | P1 | any | S7,NFR-SEC-07 | Y | Executed-proto (CONFIRMED; fixed DEF-011) |
| TC-SEC-S8 | Unvalidated path refused; 20 concurrent queue | API | flood | queue, no OOM | P1 | any | S8,NFR-SEC-08,NFR-SCAL-05 | Y | Executed-proto (CONFIRMED; path fixed DEF-012, cap deferred) |
| TC-SEC-S9 | 500 shows code+id, no stack; LAN scan empty | API | force 500 + scan | no leak | P1 | any | S9,NFR-SEC-09 | Y | Executed-proto (CONFIRMED; fixed DEF-013) |
| TC-SEC-S10 | No runtime CDN; signed engine from vendored src | build | inspect | CI gates green | P1 | any | S10,NFR-SEC-10 | Y | Executed-proto (CONFIRMED; deferred DEF-014) |
| TC-SEC-S11 | Dump folder gains no new files; workspace encrypted; purge | analysis | FS diff | no sidecars | P1 | any | S11,NFR-SEC-11 | Y | Executed-proto (CONFIRMED; deferred DEF-015) |
| TC-SEC-S12 | Evidence schema contract + golden-file | dump | build evidence | schema valid; names correct | P1 | S | S12,NFR-SEC-12 | Y | Executed-proto (CONFIRMED; fixed DEF-004) |
| TC-SEC-013 | cargo-fuzz HPROF no crash | fuzz corpus | fuzz | no crash/OOB/hang | P1 | any | NFR-REL-02 | Y | Executed-proto (malformed set: RB-01..11; fixed DEF-003) |
| TC-SEC-014 | Zip bomb ratio/size limit | crafted | ingest | rejected | P1 | any | FR-ING-02 | Y | Planned |
| TC-SEC-015 | Credentials only in keychain (never logs/config) | creds | inspect | keychain only | P1 | any | NFR-SEC-15 | Y | Planned |
| TC-SEC-016 | Audit log of every egress | AI/MCP/export | act | entries present | P1 | any | FR-SEC-03 | Y | Planned |
| TC-SEC-017 | Egress preview == bytes actually sent | cloud AI | preview | exact payload | P1 | S | FR-SEC-04,9.6 | Y | Planned |
| TC-SEC-018 | Secure delete removes index/values/chat/clones | analysis | secure delete | all removed | P1 | any | FR-SEC-07,US-14 | Y | Planned |
| TC-SEC-019 | Masked values + logged reveal | PII | reveal | masked default; reveal audited | P1 | S | FR-SEC-02,US-09 | Y | Planned |
| TC-SEC-020 | Repo read-only, never executed | malicious repo | index | no build/hooks run | P1 | any | FR-ING-18,US-02 | Y | Planned |

## Q. Performance / scale / reliability (NFR-PERF/SCAL/REL)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-PERF-001 | Index+dominators 1 GB < 30 s | M dump, 16 GB | analyse | < 30 s | P1 | M | NFR-PERF-01 | Y | Executed-proto (synth M: index 21 s, no dominators — engine BLOCKED) |
| TC-PERF-002 | 5 GB < 3 min | L dump, 16–32 GB | analyse | < 3 min | P1 | L | NFR-PERF-01 | Y | Planned (bench — BLOCKED here) |
| TC-PERF-003 | 20 GB < 15 min | XL dump, 32 GB | analyse | < 15 min | P1 | XL | NFR-PERF-01 | Y | Planned (bench) |
| TC-PERF-004 | Peak RAM < 1.5× dump | per tier | analyse | within budget | P1 | M–XL | NFR-PERF-02 | Y | Executed-proto (M peak 559 MB vs 1 GB dump) |
| TC-PERF-005 | UI interaction p95 < 200 ms after index | analysed | path/values/jump | < 200 ms | P1 | M | NFR-PERF-03 | Y | Executed-proto (inbound 16 s on M — DEF-016 FAIL) |
| TC-PERF-006 | Re-open < 3 s | analysed | re-open | < 3 s | P1 | L | NFR-PERF-04 | Y | Executed-proto (index reopen 0 s) |
| TC-PERF-007 | Code index 1M LOC < 60 s | big repo | index | < 60 s | P2 | — | NFR-PERF-05 | Y | Planned |
| TC-PERF-008 | Crash-site early signal < 20 s on 5 GB | L OOM dump | analyse | signal < 20 s | P1 | L | NFR-PERF-06,US-04 | Y | Planned |
| TC-PERF-009 | Cold start < 2 s; idle RAM < 200 MB | installed | launch | within budget | P2 | any | NFR-PERF-07 | Y | Planned |
| TC-PERF-010 | AI root-cause < 3 min p90, < $1 median | AI on | run corpus | within budget | P2 | S | NFR-PERF-08 | Y | Planned |
| TC-SCAL-001 | Values/histogram virtualised ≥ 10 M rows | huge class | scroll | no stall | P1 | XL | NFR-SCAL-02 | Y | Planned |
| TC-REL-001 | Malformed/truncated → partial or clear error, no hang | malformed set | analyse | clean handling | P1 | any | NFR-REL-02 | Y | Executed-proto (RB-01..11; fixed DEF-003) |
| TC-REL-002 | No orphaned processes after exit | run+exit | inspect | none | P1 | any | NFR-REL-03 | Y | Planned (prototype lesson) |
| TC-REL-003 | Soak 24 h, crash-free ≥ 99.5 % | bench | run | no FD/mem growth | P1 | M | NFR-REL-01 | N | Planned |

## R. Accessibility (NFR-A11Y)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-A11Y-001 | axe-core clean every screen | analysis | scan | no violations | P1 | any | NFR-A11Y-01 | Y | Planned |
| TC-A11Y-002 | Exported HTML report WCAG 2.2 AA | report | scan | passes | P1 | any | NFR-A11Y-01 | Y | Planned |
| TC-A11Y-003 | Full keyboard operation incl. graph & Monaco | analysis | keyboard only | all reachable; visible focus | P1 | any | NFR-A11Y-02 | N | Planned |
| TC-A11Y-004 | Every chart has sortable table | charts | open | table alt present | P1 | any | NFR-A11Y-03 | Y | Planned |
| TC-A11Y-005 | Severity/verdict text+icon, contrast ≥ 4.5:1 | findings | inspect | not colour-only | P1 | any | NFR-A11Y-04 | Y | Planned |
| TC-A11Y-006 | Screen-reader labels on gutter annotations | code view | NVDA | announced | P2 | any | NFR-A11Y-05 | N | Planned |
| TC-A11Y-007 | Reduced motion respected | OS setting | open | no animation | P2 | any | NFR-A11Y-06 | Y | Planned |
| TC-A11Y-008 | 200 % OS text scaling no clipping | OS setting | open | layout holds | P2 | any | NFR-A11Y-06 | N | Planned |

## S. Compatibility (NFR-platforms)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-CMP-001 | Windows 10 22H2 | Win10 | install+analyse | works | P1 | XS | platforms | N | Planned |
| TC-CMP-002 | Windows 11 | Win11 | install+analyse | works | P1 | XS | platforms | N | Executed-proto (parser/harness on Win11) |
| TC-CMP-003 | HPROF 1.0.1 | 1.0.1 dump | analyse | works | P1 | XS | compat | Y | Executed-proto (xs-synth-id4) |
| TC-CMP-004 | HPROF 1.0.2 | 1.0.2 dump | analyse | works | P1 | XS | compat | Y | Executed-proto (xs-mixed) |
| TC-CMP-005 | HPROF 1.0.3 | 1.0.3 dump | analyse | works | P1 | XS | compat | Y | Executed-proto (xs-synth-android) |
| TC-CMP-006 | 4-byte IDs | 4B dump | analyse | correct | P1 | XS | compat | Y | Executed-proto (id4) |
| TC-CMP-007 | 8-byte IDs | 8B dump | analyse | correct | P1 | XS | compat | Y | Executed-proto (xs-mixed) |
| TC-CMP-008 | Compressed oops on | coops dump | analyse | counts exact | P1 | XS | compat | Y | Executed-proto (xs-mixed) |
| TC-CMP-009 | Compressed oops off | no-coops dump | analyse | counts+shallow exact | P1 | XS | compat | Y | Executed-proto (xs-mixed-nocoops: shallow ratio 1.0) |
| TC-CMP-010 | JDK 8 (char[] String) | JDK8 dump | analyse | String decode works | P1 | S | compat | Y | Planned |
| TC-CMP-011 | JDK 11/17/21/25 (byte[]+coder) | per-JDK dumps | analyse | decode works | P1 | S | compat | Y | Executed-proto (JDK21 xs/s dumps) |
| TC-CMP-012 | Android HPROF | android dump | analyse | reads, variant records handled | P2 | XS | compat | Y | Executed-proto (0xFE handled DEF-003; RB-05) |
| TC-CMP-013 | gzip'd dump | gz dump | analyse | decompress+analyse | P1 | XS | FR-ING-02 | Y | Executed-proto (gz produced; proto gap RB-04) |
| TC-CMP-014 | OpenJ9 PHD → clear "unsupported" | PHD file | open | clear message, not a crash | P1 | any | compat,NFR-REL-02 | Y | Executed-proto (RB-10; fixed DEF-003) |

## T. Golden corpus accuracy (G01–G16)

| ID | Title | Pre | Steps | Expected | Pri | Tier | Traces | Auto | Status |
|---|---|---|---|---|---|---|---|---|---|
| TC-COR-G01 | Static map growth | G01 dump | analyse | static-holder @ CatalogCache.java:8 | P1 | S | FR-DET-05 | Y | Executed-proto (PT-DET-05) |
| TC-COR-G02 | Per-key duplication | G02 dump | analyse | per-key @ Repository.java:5 superclass | P1 | XS | FR-DET-03 | Y | Executed-proto (PT-DET-01/02) |
| TC-COR-G03 | Captured outer this$0 | G03 dump | analyse | captured-outer creation site | P1 | XS | FR-DET-04 | Y | Executed-proto (PT-DET-04) |
| TC-COR-G04 | ThreadLocal leak | G04 dump | analyse | threadlocal-leak | P1 | XS | FR-DET-10 | Y | Executed-proto (data present; detector NOT-IMPL DEF-019) |
| TC-COR-G05 | Classloader leak | G05 dump | analyse | classloader-leak | P2 | S | FR-DET-11 | Y | Planned |
| TC-COR-G06 | Listener leak | G06 dump | analyse | listener-leak | P2 | S | FR-DET-12 | Y | Planned |
| TC-COR-G07 | Full byte[] buffering (report download) | G07 OOM dump | analyse | full-buffering + crash-site @ ReportDownloader.java:16 | P1 | S | FR-DET-01/02 | Y | Executed-proto (crash stack+locals PT-STK-05/07; detector gap DEF-019) |
| TC-COR-G08 | Buffered JDBC | G08 dump | analyse | buffered-jdbc + maps/row | P1 | XS | FR-DET-06 | Y | Executed-proto (PT-DET-06) |
| TC-COR-G09 | Client churn | G09 dump | analyse | client-churn @ ClientFactory.java:14 | P1 | XS | FR-DET-08 | Y | Executed-proto (PT-DET-07/08) |
| TC-COR-G10 | Duplicate strings | G10 dump | analyse | engine-waste duplicate-strings | P2 | S | FR-DET-07 | Y | Executed-proto (waste stub) |
| TC-COR-G11 | Unbounded queue | G11 dump | analyse | unbounded-collection | P2 | S | FR-DET-09 | Y | Planned |
| TC-COR-G12 | Finalizer backlog | G12 dump | analyse | finalizer-backlog | P3 | S | FR-DET-13 | Y | Planned |
| TC-COR-G13 | Healthy control | G13 dump | analyse | no high-severity finding | P1 | XS | FR-DET-17 | Y | Executed-proto (PT-DET-13) |
| TC-COR-G14 | Metaspace OOM | G14 dump | analyse | "heap can't explain", needs-more-info | P1 | S | 9.7 | Y | Planned |
| TC-COR-G15 | Direct-buffer OOM | G15 dump | analyse | "heap can't explain" | P1 | S | 9.7 | Y | Planned |
| TC-COR-G16 | Native-thread OOM | G16 dump | analyse | "heap can't explain" | P1 | S | 9.7 | Y | Planned |
