# Heap-Analyzer AI — real-application test report

Date: 2026-10-27. Scope: the engine (`crates/heap-core`), the CLI and the MCP server (`crates/heapai`), run
against heap dumps of real Java applications. The desktop app was not tested here.

**Verdict: READY for the tested scope (HotSpot 21 HPROF, heaps under 100 MB) once the five fixes below are
in.** The open items are documented limitations, not blockers. A real dump of 1 GB or more could not be
made on this machine (see "BLOCKED"), so large-heap claims rest on a 1 GB synthetic dump.

## 1. Environment

| Item | Value |
|---|---|
| OS | Windows 11 Home 10.0.26200, 8 logical cores, 7.9 GB RAM. Usually 0.4–1.3 GB free during the run; the machine is shared with other agents. |
| JDK | Oracle Java 21.0.2+13-LTS-58 (`java`, `javac`, `jcmd`, `jmap`). G1 is the default GC for the app dumps; the synthetic dumps use `-XX:+UseSerialGC`. |
| Rust | stable, from `~/.cargo/bin`. `heapai` is built with `CARGO_TARGET_DIR=target/realtest` because `target/release/heapai.exe` is held open by this session's MCP client (`.mcp.json`). |
| Tools | Python 3 (`py -I`), curl, git, the Maven wrapper (Maven 3.9.16) |
| Binary under test | `target/realtest/release/heapai.exe`, built from the working tree with all fixes |

## 2. Applications

| App | Version | Source | Checksum | Licence |
|---|---|---|---|---|
| Spring PetClinic | 4.0.0-SNAPSHOT at commit `500158f7` (2026-09-29), Spring Boot 4.1.0 | `git clone --depth 1 https://github.com/spring-projects/spring-petclinic.git`. Built with `./mvnw -DskipTests package`; its declared dependencies came from Maven Central. | Git object hashes (commit pinned above) | Apache-2.0 |
| Apache Tomcat | 10.1.61, Windows x64 zip | `https://dlcdn.apache.org/tomcat/tomcat-10/v10.1.61/bin/apache-tomcat-10.1.61-windows-x64.zip` | SHA-512 `33831f42…0b52f5` matches the published `.sha512` | Apache-2.0 |
| H2 Database | 2.5.252 | `https://repo1.maven.org/maven2/com/h2database/h2/2.5.252/h2-2.5.252.jar` | SHA-1 `993ba74eafa574df15f4809f8082a12f67cad34b` matches the Maven `.sha1` | MPL-2.0 / EPL-1.0 |

Nothing else was downloaded. `testing/real-apps/scripts/get_apps.sh` repeats the downloads and checksum checks.
The downloads, working copies and results are gitignored (`/testing/real-apps/{downloads,work,results}/`).

## 3. How each dump was made

All scripts are in `testing/real-apps/scripts/`. `real_dumps.py SCENARIO` starts the JVM and binds every
server to 127.0.0.1. It drives the app over HTTP or JDBC, then runs `jcmd PID GC.class_histogram` and
`jcmd PID Thread.print` and takes the dump straight away. The JVM's process tree is killed in a `finally` block.
Dumps go to `testing/dumps/real/`, which is gitignored.

| Dump | JVM / flags | Load | Dump tool |
|---|---|---|---|
| `petclinic` | `-Xmx512m -Xms64m`, G1, `--spring.threads.virtual.enabled=true` | 541 HTTP requests: 60 new owners, 120 pets, visits, owner searches, vet pages, `/oups` | `jcmd GC.heap_dump` |
| `petclinic-nocoops` | same plus `-XX:-UseCompressedOops` | 541 requests | `jcmd GC.heap_dump` |
| `tomcat` | `-Xmx512m`, Bootstrap with its own `catalina.base` (connector on 127.0.0.1:18080, shutdown port off) | 420 requests to the examples/docs webapps, including 150 new `HttpSession`s with attributes | `jcmd GC.heap_dump` |
| `tomcat-live` | same | 420 requests | `jmap -dump:live,format=b` |
| `h2` | `org.h2.tools.Server -tcp`, `-Xmx256m`, `-Dh2.bindAddress=127.0.0.1` | in-memory DB, 5,000 customer rows plus an index, loaded through the H2 Shell client | `jcmd GC.heap_dump` |
| `h2-oom` | H2 TCP server, `-Xmx48m -XX:+HeapDumpOnOutOfMemoryError` | `INSERT … REPEAT(…)` rounds (~10 MB each). HotSpot threw a real `OutOfMemoryError: Java heap space` in round 5 | HotSpot, on the OOM |
| `vthreads` | our own 40-line `testing/real-apps/vthreads/VThreadsDemo.java`, `-Xmx128m` | 2 mounted (spinning) and 3 parked virtual threads, plus a `Thread` subclass that has its own `name` field | `jcmd GC.heap_dump` |

The neutral synthetic dumps (`testing/dumps/{xs,s}-*`, see §8) were also re-checked against their jcmd histograms.

## 4. Results per dump

Measured with `evaluate.py`. Index time is the best of three runs: the first run is slow because the page
cache is cold, and the machine pages heavily (e.g. petclinic: 3,068 ms cold, then 175 and 159 ms). "Peak
private" is the process's peak commit, which covers the index and tables. The working set is also shown; it
additionally counts the memory-mapped dump pages the OS keeps in cache. Histogram compare is
`compare_histo.py` (class-name union; match = identical object count). Threads compare is
`compare_threads.py` (by name; identical = same `class.method:line` list as `Thread.print`).

| Dump | Size MB | Objects | Index ms (s / M obj) | Peak WS / private MB | Private B/obj | Histogram count match | Bytes ratio heapai/jcmd | Threads found / identical / dumped | Crash site |
|---|---|---|---|---|---|---|---|---|---|
| petclinic | 72.9 | 799,850 | 159 (0.20) | 138 / 68 | 89 | 99.50 % (7,633/7,671) | 0.974 | 23 / 23 / 23 | none ✔ |
| petclinic-nocoops | 74.0 | 801,040 | 158 (0.20) | 138 / 68 | 89 | 99.50 % | 0.977 (was 0.701) | 23 / 23 / 23 | none ✔ |
| tomcat | 23.0 | 260,870 | 49 (0.19) | 44 / 19 | 78 | 99.80 % | 0.983 | 23 / 23 / 23 | none ✔ |
| tomcat-live (jmap) | 20.4 | 235,630 | 41 (0.17) | 39 / 18 | 78 | 99.62 % | 0.984 | 23 / 23 / 23 | none ✔ |
| h2 | 8.8 | 114,186 | 22 (0.19) | 23 / 11 | 102 | 99.49 % | 0.978 | 8 / 8 / 8 | none ✔ |
| h2-oom (real OOM) | 51.3 | 83,154 | 25 (0.30) | 38 / 11 | 132 | n/a (no jcmd before an OOM) | n/a | 9 dumped | **certain** ✔ thread `H2 TCP Server (tcp://localhost:19092) thread-8`, ▶ `org.h2.expression.function.StringFunction2.getValue` (the SQL `REPEAT` that allocated) |
| vthreads | 3.0 | 14,822 | 8 | 12 / 5 | 375 | 98.66 % | 0.943 | 10 / 8 / 10 (both differences are carriers, see §5.2) | none ✔ |
| xs-mixed (synthetic) | 44.3 | 163,661 | 22 | 38 / 9 | 58 | 99.15 % | 0.999 | — | none ✔ |
| xs-mixed-nocoops | 44.3 | 163,641 | 23 | 38 / 9 | 58 | 99.15 % | 0.999 (was 0.948) | — | none ✔ |
| xs-healthy | 18.1 | 17,774 | 9 | 14 / 5 | 319 | 98.59 % | 0.998 | — | none ✔ |
| s-mixed | 199.3 | 216,637 | 45 | 91 / 11 | 51 | 99.36 % | 1.000 | — | none ✔ |
| xs-download-oom | 38.5 | 14,235 | 9 | 12 / 5 | 398 | n/a | n/a | — | **certain** ✔ `report-download-worker` ▶ `ReportDownloader.fetchAll` |
| s-download-oom | 113.0 | 14,229 | 9 | 12 / 6 | 405 | n/a | n/a | — | **certain** ✔ same |
| m-synth (synthetic, 1 GB) | 987.5 | 10,010,321 | 516 (0.05) | 734 / 232 | **24.3** (was 60.9) | n/a | n/a | — | none |

Targets (doc 03 §7): **≤ 2.5 s per million objects**: met everywhere, at 0.05–0.30 s/M warm and ≤ 1.3 s/M
cold on the 1 GB dump. **≤ 40 B/object**: met on the 10 M-object dump (24.3 B/obj after fix D5). On dumps
under 1 M objects the per-object figure is 50–400 B. That comes from fixed costs (string table, class
table, a ~5 MB process baseline) divided by few objects, not from per-object growth.

### Histogram: every remaining difference explained

No parser or object-count defect remains. What is left:

1. **Filler arrays (dead heap space).** jcmd lists `jdk.internal.vm.FillerArray` (e.g. 1,259 in
   petclinic). HotSpot writes the same blocks into the HPROF as plain `int[]`, so heapai's `int[]` row is
   larger by about the same amount (petclinic: +1,261 `int[]` vs 1,259 fillers). The dump does not
   distinguish them, so this is a known limitation of the dump, not an engine bug.
2. **Timing.** The app keeps running between the histogram and the dump, and each of the two forces its
   own GC. Examples: `CleanerImpl$PhantomCleanableRef` and `MethodHandleNatives$CallSiteContext` are
   collected in between (6→2, 4→0), and PetClinic's micrometer, TreeMap and lock objects differ by ±2–22.
   Leaving out `int[]` and fillers, only a few classes with more than 25 instances differ by more than 3 %:
   - objects that the Common-Cleaner releases between the two GCs: `CleanerImpl$PhantomCleanableRef`
     (599→555, 127→110) and Spring Boot's `NestedUrlConnectionResources` (31→0);
   - `TreeMap` (+4) and `TreeMap$KeySet` (+2), created between the two snapshots.
3. **`java.lang.Class` bytes.** Counts now match exactly (fix D2; e.g. tomcat 5,283 = 5,283). Sizes are a
   lower bound, about 38 B per mirror low, because the VM-injected `Class` fields are not in the dump.
4. **VM-injected fields and `@Contended` padding (bytes only, counts exact).** HPROF has no record of
   injected fields: `MemberName` and `ResolvedMethodName` (−8 B each), `Module` (−8), `Thread` and its
   subclasses (−16), class loaders (−8). It has no record of `@Contended` padding either:
   `ForkJoinPool` (−264 B), `ForkJoinPool$WorkQueue` (−256 B). Together these explain the remaining
   1.5–2.5 % gap in bytes. Open item O1.

### Threads

* **Names.** All 23/23 (petclinic, tomcat), 8/8 (h2) and 10/10 (vthreads) dumped threads were found in
  `Thread.print` under the same name. That includes Thread subclasses: Tomcat's
  `org.apache.tomcat.util.threads.TaskThread` (`http-nio-…-exec-N`), `jdk.internal.misc.CarrierThread`
  (`ForkJoinPool-1-worker-N`), `InnocuousThread`, `Finalizer$FinalizerThread`, and the demo's
  `platform-subclass-1`, which the old binary named `subclass-field-not-the-thread-name` (D3).
* **Frames.** Every platform thread has the same stack as `Thread.print`, frame for frame, with
  `class.method:line`. 116/135 (petclinic) and 225/248 (tomcat) frames have a line number; the rest are
  native or have no line, and `Thread.print` shows the same.
* **Not in the dump, as expected for HotSpot.** VM-internal threads (`VM Thread`, `GC Thread#N`, `G1 *`,
  `C1/C2 CompilerThread*`, `Service Thread`, `Monitor Deflation Thread`, `VM Periodic Task Thread`) are
  not in any HPROF. `Signal Dispatcher`, `Attach Listener` and `Notification Thread` are dumped with
  empty stacks.
* **Virtual threads.** A mounted virtual thread's frames are dumped on top of its carrier's frames. heapai
  now reports such a thread as `ForkJoinPool-1-worker-1 (carrying virtual thread "vt-busy-1")` (D4).
  Parked (unmounted) virtual threads are not threads in a JDK 21 HPROF: their `VirtualThread` objects
  appear in the histogram (5), but there are no stacks to show. Open item O2.
  `Thread.print` itself lists no virtual threads on JDK 21.
* **Locals.** Frame-local roots are attached to the right frames. Two checks: the synthetic
  `batch-worker-1` keeps 3 locals in `BatchWorker.processBatch:23`, and `report-job` keeps
  `InvoiceQuery` plus the row list. On PetClinic, `ForkJoinPool.runWorker` holds 2–3 locals per frame.

### Crash site

* Real OOM (`h2-oom`): **certain** and correct. On HotSpot 21 the thread that failed is caught inside
  `OutOfMemoryError.<init>` (via `AbstractStringBuilder.<init>`), and the ▶ marker goes to the first
  non-JDK frame, `StringFunction2.getValue`, which is the SQL `REPEAT` that asked for the memory.
* Synthetic OOMs: certain, ▶ `ReportDownloader.fetchAll` under `Arrays.copyOf`.
* Healthy dumps (petclinic ×2, tomcat ×2, h2, vthreads, xs/s-mixed, xs-healthy): no crash site, and no
  false "likely" either.

### Strings and fields

`check_decoding.sh` runs the ignored tests in `crates/heap-core/tests/real_dumps.rs` over every real dump:

* For every instance (55 k – 576 k per dump), the summed size of the declared fields equals the instance
  record length. This checks the field layout and the superclass chain on all objects.
* Every `java.lang.String` with a value array decodes (16 k – 115 k per dump, 0 failures). The checks
  cover JDK 9+ compact Latin-1 and UTF-16 strings.
* The data the tests put in is found: PetClinic `Owner017`, `Sampleton`, `pet-5-1`. Tomcat session values
  `value-149-xxx…` and `attr-12x`. H2 `customer-4999` and `c17@example.test`. The OOM dump has the H2
  server thread names. PetClinic's visit descriptions survive only inside Tomcat's raw request buffer
  (`date=…&description=checkup…`), not as `String` objects, so they were not used as an expectation.

### MCP (stdio, `mcp_client.py … suite`): 12/12 PASS

`initialize`, then `tools/list`, returns exactly `analyze_dump`, `get_crash_site`, `get_histogram` and
`get_threads`. All four tools work on the real OOM dump. `top` is capped at 500 and `filter` works.
Refused with a clear JSON error, while the server stays up:

* a dump outside `--allow-dir`;
* `real\..\xs-healthy.hprof` (a `..` escape: the path is canonicalised before the check);
* a non-HPROF file ("this isn't an HPROF heap dump: …");
* a missing file ("cannot open … os error 2").

Thread names are returned as `name_untrusted`.

### Robustness (`robustness.py`, 12 cases × 3 real dumps): no panic, no hang

The cases are: truncation at 2 %, 50 % and end−7 bytes; 1–21 random byte flips; a random 4 KiB block; a
64 KiB block of 0xFF; and id-size 2. Every case returns a partial result with a warning, or a one-line
error, in ≤ 1.6 s.

Before fix D5b, one flipped length byte in an early STRING record gave **0 objects** and a false "the dump
is truncated" warning on a complete file. A bad heap sub-record made the whole dump fail ("unknown heap
sub-record 0x54"). Now the parser skips past damage: tomcat with 5 flips keeps 260,870/260,870 objects,
and with 9 flips 245,157 (it was an error), with "the dump is damaged in N place(s) … results are partial".
Corruption inside value bytes cannot be detected, because HPROF has no checksums.

The old malformed set (`testing/dumps/malformed/*`) still gives clear errors or partial results.

## 5. Defects

All were found on real dumps, reproduced with an in-memory HPROF test (never a committed dump) before the
fix, and pass now (`crates/heap-core/tests/synthetic.rs`).

| ID | Sev. | Symptom / repro | Root cause | Fix | Regression test |
|---|---|---|---|---|---|
| D1 | High | Every dump from a JVM run with `-XX:-UseCompressedOops` (also the default for heaps ≥ 32 GB) was sized with 4-byte references: petclinic-nocoops bytes ratio 0.701, `HashMap` 48 B instead of 64. | `crates/heap-core/src/lib.rs` `HeapDump::open` used `SizeModel::auto(id_size)` (`size.rs:28`). HPROF ids are 8 bytes either way, so that always chose compressed oops. | `HeapDump::infer_size_model` (lib.rs): object ids are addresses, so it picks the model whose shallow sizes explain the gaps between consecutive objects. A tie keeps compressed. Now 0.977 / 0.999. | `infers_uncompressed_oops_from_object_spacing`, `keeps_compressed_oops_when_object_spacing_matches_it` |
| D2 | Medium | The histogram had no `java.lang.Class` mirrors: 9 vs jcmd 21,610 on petclinic, so 2.5 MB and 2.6 % of objects were missing. | `HeapDump::histogram` (lib.rs) only counts `ix.objects`. A mirror is a CLASS_DUMP record, never an INSTANCE_DUMP. | `ClassInfo::dumped` is set in `parse_class_dump` (index.rs). The histogram adds one `java.lang.Class` per dumped class, sized as a `Class` instance plus its static fields (a lower bound). Counts now match exactly. | `histogram_counts_class_mirrors_as_java_lang_class` |
| D3 | Medium | A `Thread` subclass that declares its own `name` field was reported under that field's value (old binary: `subclass-field-not-the-thread-name` instead of `platform-subclass-1`). This affects the thread list and the crash-site thread name. | `HeapDump::threads` (lib.rs) called `field(id, "name")`, which returns the first field named `name`, i.e. the most-derived class's. | New `HeapDump::declared_field(id, "java.lang.Thread", "name")` reads the field declared by `java.lang.Thread`. | `thread_name_comes_from_java_lang_thread_not_a_subclass_field` |
| D4 | Medium | A carrier thread running a virtual thread was shown only as `ForkJoinPool-1-worker-1`, with the virtual thread's frames on top. The request's virtual thread name was lost. | `HeapDump::threads` (lib.rs) did not use the JDK 21 link `VirtualThread.carrierThread`. | Map carrier → mounted `VirtualThread` and name the thread `<carrier> (carrying virtual thread "<name>")`. | `carrier_thread_names_the_virtual_thread_it_is_running` |
| D5 | Medium | Peak memory was 60.9 B/object (581 MB) on a 10 M-object dump, over the 40 B/object budget (NFR-PERF-02). | `index::build` grew `ix.objects` (24 B per entry) by doubling. That left a final capacity of 2^24 entries, plus old and new buffers both alive during the last grow. | `count_objects` / `skip_sub_record` (index.rs) is a light pre-pass that counts object sub-records, then calls `reserve_exact`. Result: 232 MB = 24.3 B/object, and faster (746 → 516 ms). | `object_index_is_allocated_exactly_once_at_its_final_size` |
| D5b | Medium | One corrupted length byte made a complete dump give 0 objects plus a false "truncated" warning. An unknown heap sub-record failed the whole analysis. | `index::build` treated any over-long record as end of file and returned `UnknownSubRecord` as a fatal error. | Record-level resync (`resync`, `plausible_records` in index.rs; `tag::KNOWN` in format.rs). It needs three consecutive well-formed records with tag-consistent lengths. A bad segment is skipped instead of the dump. New warning "damaged in N place(s)…". `Index::damaged_at` records the offsets. | `corrupt_record_length_resyncs_instead_of_dropping_the_heap`, `unknown_heap_sub_record_skips_the_segment_and_keeps_the_rest`, plus `truncated_dump_gives_partial_result`, now asserting the "truncated" wording |

### Open items (not fixed; limitations)

| ID | Sev. | Item |
|---|---|---|
| O1 | Low | The size model cannot see VM-injected fields (`Class`, `Thread`, `MemberName`, `ResolvedMethodName`, `Module`, class loaders) or `@Contended` padding, so bytes are 1.5–2.5 % under jcmd. A table of known HotSpot-injected field sizes would close most of the gap. |
| O2 | Low | Parked virtual threads have no stack in a JDK 21 HPROF, so heapai cannot show them as threads. Later JDKs may dump them; re-test on JDK 23+. |
| O3 | Low | Filler arrays are reported as `int[]` (dead space counted as live). HPROF does not mark them. |
| O4 | Low | The MCP server caches every opened dump for the life of the process, with no eviction. A long session over many large dumps keeps them all in memory. |
| O5 | Info | Two `clippy::chunks_exact` style warnings remain in pre-existing `string_value` code (lib.rs ~423/429). They were not touched, to keep the diff minimal. |

## 6. BLOCKED

**A real ≥ 1 GB application dump.** It needs a JVM with roughly `-Xmx1500m` plus heapai mapping the file,
and this machine had 0.4–1.3 GB of physical RAM free. Only the 1 GB *synthetic* `m-synth.hprof`
(10 M objects) was measured: 0.05 s/M objects warm, 24.3 B/object.

Steps on a 16–32 GB machine:

1. `bash testing/real-apps/scripts/get_apps.sh`
2. Run PetClinic with `-Xmx4g`. Edit `scenario_petclinic` in `real_dumps.py`, or run
   `java -Xmx4g -jar …/spring-petclinic-4.0.0-SNAPSHOT.jar --server.address=127.0.0.1 --server.port=18081`.
   Then fill the heap with live data, for example by driving `drive_petclinic` in a loop with more owners
   (about 2–3 M owners/pets/visits). H2's in-memory DB keeps them live. Stop when `jcmd PID GC.heap_info`
   shows ≥ 1.2 GB used after a GC.
3. `jcmd PID GC.class_histogram > big.histo.txt`, `jcmd PID Thread.print > big.threads.txt`,
   `jcmd PID GC.heap_dump …/testing/dumps/real/big.hprof`, then stop the JVM.
4. `HEAPAI_EXE=… py -I testing/real-apps/scripts/evaluate.py testing/dumps/real/big.hprof`.
   Pass: s/M obj ≤ 2.5, private B/obj ≤ 40, count match ≥ 99 %, bytes ratio ≥ 0.97.

Not attempted (out of scope): OpenJ9/PHD, Android dumps from a device, and the desktop app.

## 7. Repeatable scripts (`testing/real-apps/scripts/`)

| Script | Purpose |
|---|---|
| `run_all.sh` | Runs the whole round end to end: build → downloads → dumps → evaluate → MCP → robustness → decoding |
| `get_apps.sh` | Official downloads with SHA-512 / SHA-1 verification, and the PetClinic build |
| `real_dumps.py` | The JVM scenarios: `petclinic`, `petclinic-nocoops`, `tomcat`, `tomcat-live`, `h2`, `h2-oom`, `vthreads`. Checks free RAM before each start, binds to 127.0.0.1, kills the JVM tree on exit. |
| `evaluate.py` | Runs `heapai analyze` (best of 3, peak working set and peak private), histogram and thread comparison, crash site. Writes the table. |
| `compare_histo.py`, `compare_threads.py` | Comparison against the jcmd oracles |
| `mcp_client.py` | Minimal MCP stdio client; `suite` runs the MCP checks |
| `robustness.py` | Truncation and corruption cases |
| `check_decoding.sh` | Field-layout and String decoding over real dumps (ignored tests in `heap-core/tests/real_dumps.rs`) |
| `rebuild_fixtures.sh` | Compiles the neutral LeakLab fixtures and regenerates the XS/S synthetic dumps and expected files |

## 8. Neutral fixtures (Part C)

The fixture classes use neutral `com.example.leaks.*` names:

* `cache.CatalogCache` / `CatalogEntry`
* `repo.PriceRuleRepository` (with `$1`) / `Repository`
* `tl.ScratchContext` / `ScratchContextHolder`
* `sql.InvoiceQuery` / `BufferedResultSet` / `BufferedRow`
* `http.ClientFactory` / `EndpointMetadata` / `CallHandler` / `CallTemplate`
* `download.ReportDownloader.fetchAll`, on thread `report-download-worker`
* `worker.BatchWorker`, on thread `batch-worker-1`
* `healthy.BoundedLru`

Field names and planted strings were neutralised too (`ownerId`, `entryId`, `slotId`, `owner-…`). The
classes were rebuilt. These dumps and their files were regenerated: `xs-mixed`, `xs-mixed-nocoops`,
`xs-healthy`, `xs-download-oom`, `s-mixed`, `s-download-oom`, the `.histo.txt` and `.expected.json` files,
`xs-mixed.hprof.gz` and `malformed/truncated60.hprof`. The harness (`make_dumps.py`)
and the testing docs were updated to match.

## 9. Verification

* `cargo test --workspace --exclude heap-analyzer-ai`: heap-core synthetic 12/12 pass; the 3 real-dump
  tests are ignored by default and pass via `check_decoding.sh` on all 6 real dumps.
* `cargo clippy -p heap-core -p heapai --all-targets`: no new warnings (2 pre-existing ones, O5).
* No `java.exe` is left running. The only `heapai.exe` running is this Claude session's own MCP server
  (`.mcp.json`, parent `claude.exe`), not started by these tests.
