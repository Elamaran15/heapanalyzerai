# Product Requirements Document — OOM Analyzer

> **Working name:** OOM Analyzer; CLI `oomx` (placeholders). Final name pending trademark clearance (P9, Q1). The
> name must not contain "lens", "HeapLens" or "HeapQL".

---

## 1. Document control

| Field | Value |
|---|---|
| Document | 04-PRD.md — Product Requirements Document |
| Version | **0.2** |
| Date | 2026-10-27 |
| Status | **Draft for founder approval**. Engineering may size against it. |
| Owner | Founder |
| Authors | BA agent (v0.1); CTO (v0.2 revision) |
| Inputs | 01 CTO review · 02 market research · **03 CTO decision v2 (architecture & open-source stack)** · **05 independent review** · 06 test strategy · **07 verified open-source list** · `testing/` execution report |
| Governing decisions | **Doc 03 v2 is authoritative for architecture, stack, performance targets and timeline.** Where this PRD and doc 03 v2 differ, doc 03 v2 wins until an ADR changes it. |
| Next review | After the founder resolves the open items in §16 (name, signing). Then v1.0 = baseline for Phase 1. |

**Conventions.** Requirement IDs are stable and never re-used. Removed requirements stay listed as *Withdrawn* or
*Merged*. Priority uses MoSCoW (**M**ust / **S**hould / **C**ould / **W**on't-this-release). Release is **MVP**
(private beta), **GA** (v1.0), **v1.1** or **v2**. "Dump" = a JVM heap dump in HPROF format. "Sources" = any code the
user connects. "Assessment" = an AI judgement about a finding. It is advisory and labelled, never a "verification"
(P7). User-facing text in this document is written the way the product should say it.

**Change log**

| Version | Date | Change |
|---|---|---|
| 0.1 | 2026-10-27 | First draft (BA agent) |
| 0.2 | 2026-10-27 | Aligned with doc 03 v2 and doc 05. The main changes are below. |

v0.2 in detail:
- **Engine and principles.** We build our own engine, and adopt the Core Project Principles.
- **Bring your own AI.** Users connect whatever AI they have: API key, local model, Claude Code / Codex CLI subscription, or their own agent via MCP.
- **Timeline and scope.** Realistic timeline (beta ≈ Jun–Jul 2027, GA ≈ Dec 2027–Jan 2028) and a cut MVP.
- **Performance.** Targets are set per object count and bounded by RAM.
- **Motivating incident.** A synthetic one, built by us.
- **Dependencies.** Licence facts are corrected; dagre replaces elkjs; NSIS replaces MSI.
- **AI output.** Claims are schema-enforced; "verdicts" are renamed "assessments".
- **MCP.** Proxy model, per-session approval, and no raw heap strings by default.
- **Inputs.** Input formats and the object size model are specified.
- **KPIs.** Dev and held-out corpus split, with confidence intervals.
- **Pricing.** Tiers aligned with releases, and the decompiler is now free.
- **New content.** Risks R16–R22 and §18 Operational readiness.

---

## 2. Problem statement and evidence

### 2.1 Motivating scenario (synthetic, reproduced in our corpus)

> This scenario is **built by us** as a reproducer app in `bench/reproducers/` (P6). It mirrors a common class of
> real incidents without using any customer data.

At **02:00** a scheduled job in a reporting service dies with `java.lang.OutOfMemoryError`. The JVM writes a
**1.1 GB** heap dump. Here is why the dump alone doesn't get anyone to the cause:

1. **Class-level tools give a true but unhelpful answer.** Leak-suspect views report a JDK collection
   (`java.util.LinkedHashMap`) retaining almost the whole heap. That's correct, and it tells the on-call engineer
   nothing about *their* code.
2. **The real cause is outside the team's repository.** The thread that died was *constructing the
   `OutOfMemoryError`* inside `ByteArrayOutputStream.toByteArray`. That call comes from a cloud SDK's
   "download whole object as bytes" method, called by an internal library (not in the checked-out repo), which is
   called by the team's cron job (which *is* in the repo). This is an **uncapped, fully buffered download**.
3. **Contributing waste is subtle.**
   - HTTP clients are **rebuilt on every call** and retained, using about 30 % of the heap.
   - A per-account cache holds an outer object through an inner class's hidden `this$0` reference.
   - A small static cache has no size limit.
4. **Diagnosing it by hand takes an expert hours.** It needs custom scripts, field-by-field decoding, and reading
   thread stacks and source code side by side.
5. **The fix is simple once known.** Stream the download (or check its size first), share one HTTP client, and bound
   the caches. The *diagnosis* is the expensive part.

> **Problem statement.** When a Java service runs out of memory, the people who receive the heap dump are usually
> on-call SREs, support engineers, and developers who aren't JVM-memory experts. They can't get from "here is a 2 GB
> file" to "this line of our code, with these values, caused it, and here is the fix" without hours of expert work,
> unsafe tooling, or uploading highly sensitive data to a third-party cloud.

### 2.2 Evidence that the problem is general (doc 02, as corrected by doc 05)

| Evidence | Source |
|---|---|
| Mainstream tools (Eclipse MAT, YourKit, JProfiler, VisualVM) centre on **classes and object graphs**. Few combine heap facts, decoded values, the user's own code at the deployed version, and a plain-language story in one workflow. Upstream HeapLens offers source navigation and AI chat, so the gap is in *combination and trust*, not any single feature. | doc 02 §1; doc 05 02-2, 01-12 |
| Non-developers (SRE, support, managers) are **under-served**. Tools assume a JVM-memory expert. | doc 02 obs. 3 |
| **Privacy is the #1 objection** to cloud/AI analysis. Dumps contain passwords, tokens and personal data. Several analysers are upload-first. | doc 02 obs. 4; doc 01 §4 |
| The heap engine is **commoditised**: MAT (EPL-2.0), HeapLens (Apache-2.0), Shark (Apache-2.0). Speed alone doesn't win. | doc 02 obs. 1 (corrected) |
| Developers already pay for AI (Claude, ChatGPT/Codex, Gemini, company gateways). They expect tools to **use the AI they already have**, not sell them another. | founder decision; doc 03 v2 §4A |
| Many real incidents are **outside the repo** (libraries) or **outside the heap** (Metaspace, direct buffers, container limits). | doc 02 D4, D9 |

### 2.3 Why now
- LLMs with tool use and structured output can do the *investigation* step reliably **if** they are bounded to
  typed, deterministic tools and every claim must cite evidence (doc 03 v2 §4).
- Agent CLIs (Claude Code, Codex CLI, Gemini CLI) and MCP are mainstream. One product can serve every user's AI
  without being an AI vendor itself (doc 03 v2 §4A).
- Tauri 2 + Rust make a small, signed, offline desktop app practical (doc 03 v2 §2.3).

---

## 3. Goals and non-goals

### 3.1 Product goals (v1.0 GA)

| ID | Goal | Measured by (§10) |
|---|---|---|
| G1 | Turn a dump + sources into a **code-linked, evidence-backed root cause** that a non-expert can act on. | Time-to-root-cause; held-out corpus recall |
| G2 | **Beat class-level leak-suspect views** on the *held-out* corpus for "is the true root cause in the top 3 findings?". The method is published and reproducible. | Held-out top-3 recall vs MAT Leak Suspects |
| G3 | **Local-first and safe by construction.** Nothing leaves the machine without explicit, previewed consent; every defect class S1–S13 is prevented. | Security suite; external pen test; zero unconsented egress |
| G4 | **IDE-grade code view** with heap facts on the lines that matter. | Usability task success |
| G5 | **Understandable by non-coders** via Plain-language mode, incident story and one-click ticket. | Support-persona task success ≥ 80 % |
| G6 | **Works with any AI the user has.** API key, local model, agent-CLI subscription, or their own agent via MCP, all under the same safety rules. | % activated users with AI connected; paths used |
| G7 | **Download-and-run.** One signed installer, works offline, first result in minutes. | Install-to-first-finding time |

### 3.2 Non-goals (explicit)

| ID | Non-goal | Why / when it may be revisited |
|---|---|---|
| NG1 | **Not a live APM or profiler** in v1. | Different product and buyer. A v2 *capture helper* only. |
| NG2 | **No cloud upload** of dumps to us, ever in v1. No vendor backend receives dumps. | Team server (v2) is self-hosted. |
| NG3 | **No non-JVM languages** in v1. Source correlation: Java at MVP, Kotlin at GA, Scala v1.1. | After GA traction. |
| NG4 | **Android HPROF and OpenJ9 PHD** are detected and explained at MVP, not analysed. Android support decided for GA (Shark as oracle). | GA / v2 |
| NG5 | **No automatic code changes or merges.** We propose patches; a human applies them. | Product principle. |
| NG6 | **Never builds or runs the user's code** in v1. | v2 sandboxed tests at most. |
| NG7 | **Not a general Java IDE.** The code view is read-only. | Permanent. |
| NG8 | **No network listener by default.** The UI uses Tauri IPC. An optional loopback browser mode arrives at GA. No LAN mode until the Team server. | v2 |
| NG9 | **Non-heap OOM root cause** from GC logs, JFR, NMT and thread dumps is not in v1.0. | v2 |
| NG10 | **We are not an AI provider.** No bundled AI credits before v1.1 (Q6). | v1.1 at the earliest |

---

## 4. Personas

| ID | Persona | Expertise | Jobs-to-be-done | Primary features |
|---|---|---|---|---|
| P1 | **Dev — Backend developer** ("Arjun") | Strong Java, weak on heap internals | *When a dump lands on my desk, I want the exact lines and values responsible, so I can fix it and prove the fix.* | IDE view, retention graph, values, AI fix diff (GA) |
| P2 | **SRE — On-call engineer** ("Priya") | Strong ops, reads code slowly | *When prod OOMs at 3 a.m., I want to know in 10 minutes whether to restart, roll back, or page a team, and which team.* | Incident story, severity, ticket export |
| P3 | **Support — Support/QA engineer, non-coder** ("Marco") | Follows steps; can't read Java | *When a customer sends a dump, I want a clear report to attach and to say whose data and which feature is involved.* | Plain mode, "Whose data", HTML report |
| P4 | **EM — Engineering manager** ("Dana") | Former dev | *Is this the same leak as last month? Is it getting worse?* | Compare (GA), timeline (v1.1) |
| P5 | **Agent user** — developer in Claude Code, Codex, Cursor, Copilot or Gemini CLI | Expert in their tools | *I want my coding agent to investigate the OOM with real data and propose the patch in my repo.* | MCP server |
| P6 | **SecOps — Security/compliance reviewer** ("Femi") | Security expert | *I must approve this tool: prove dumps and personal data stay controlled, and control which AI it may use.* | Redaction, audit log, offline mode, AI provider policy (GA), SBOM |

### 4.1 Day in the life — P2, on-call SRE (Priya)
- **03:07** Alert: `orders-batch` pods restarting with `OutOfMemoryError`. Kubernetes wrote `java_pid1.hprof`
  (2.3 GB) to a mounted volume. Priya copies it to her 32 GB laptop.
- **03:12** She drops the file on OOM Analyzer. Her saved source profile "orders-service" is suggested because the
  service name matches. She types tag `v4.18.2` from the deploy log (at GA the version picker suggests it when the
  dump carries version evidence, best effort). She clicks **Analyse**.
- **03:13** Progress shows an early signal: *"The process died while building a 512 MB byte array inside
  `ReportExporter.export`."*
- **03:16** The Overview in **Plain-language mode** says: *"A nightly export job loaded an entire customer report into
  memory at once. Severity: High. Crash site: certain."*
  - A **"Suggested next steps"** box, labelled as suggestions with their evidence, says: *"This job is scheduled
    again at 04:00 (from code: `@Scheduled` cron at `ReportJobs.java:31`). Consider pausing it or rolling back."*
- **03:19** **Create ticket → Jira (copy Markdown)**. Values are redacted. She pages the Reports team.
- **Morning** The developer receives the **exported HTML report** and opens the same dump in their own copy of the
  app to continue in the IDE view.

### 4.2 Day in the life — P3, non-coder support engineer (Marco)
- **10:00** A customer ticket includes a zipped dump. Marco has never opened one before.
- **10:02** During onboarding he picked *Support / not a programmer*, so the app is in **Plain-language mode** with
  glossary tooltips on.
- **10:04** He drags the zip in. The app unpacks it safely. His team lead's source profile is already set up, with a
  read-only token in the OS keychain.
- **10:09** The story reads: *"Memory was mostly used by saved search results for **one tenant** (82 % of search
  objects). Each search kept a full copy of its results."* A **"Whose data is this?"** card lists the top tenants.
  Personal data is masked.
- **10:12** He hovers over "retained size" and reads: *"How much memory would be freed if this object disappeared."*
- **10:15** **Export → Customer-safe report (HTML)**: secrets and personal data masked, no local paths. Escalated.

---

## 5. User journeys / key flows

### J1 — First-run onboarding
1. The user downloads the signed **`setup.exe`** (NSIS) and installs it per-user without admin rights. SmartScreen
   shows the verified publisher.
2. Welcome screen: *"Runs on your computer. Your dump never leaves it unless you say so. Works offline."*
3. **"What best describes you?"** sets Plain or Expert mode and the home cards. It can be changed anytime.
4. **Connect your AI (skippable, AI is Off by default)**. The app auto-detects what's available and shows only
   relevant options:
   - **Use an AI tool you already have**: detected **Claude Code** / **Codex CLI** logins ("uses your plan; no key
     needed").
   - **Use a local model**: detected Ollama / LM Studio on localhost.
   - **Add an API key**: Anthropic, OpenAI, or "Other (OpenAI-compatible URL)" for gateways and other providers. The
     key is tested with a no-data ping and stored in the OS keychain.
   - **Use the app from my own agent (MCP)**: links to J9.
   - Each option shows a one-line privacy note and the capability tier detected by the probe (FR-AI-18).
5. **Try a sample**: the sample dump + sample repo are **downloaded on demand**, followed by a 3-step guided tour.
6. Telemetry prompt: off by default, with an exact description of what would be sent.
7. Home, with "Open a heap dump" as the primary button.

### J2 — Open a dump and connect code
1. **Choose the dump** by drag-drop, native picker, or recent list. Accepted: `.hprof`, `.hprof.gz`, `.zip`/`.tar.gz`
   containing one dump.
   - The app validates the file and shows size, JVM version, ID size, capture time, and (if present) host/service
     name.
   - **Unsupported inputs get clear guidance**: OpenJ9 PHD, Android HPROF, a truncated dump (partial analysis offered),
     or not a dump at all (FR-ING-21).
   - **RAM pre-check**: if the estimated object count exceeds this machine's budget, the app says so *before* starting
     and gives the exact guidance (FR-ENG-15).
2. **Connect code (optional, recommended)**. More than one source can be added:
   - **Local folder**, with Maven/Gradle module detection (MVP).
   - **Git over HTTPS**, no auth or a personal access token (MVP); SSH and OAuth sign-in at GA.
   - **Zip/tar** source archive with traversal, symlink and size checks (MVP).
   - **SVN** via the user's installed `svn` client (GA).
   - **Library source jars** from the local Maven/Gradle cache (GA). **Decompile** with Vineflower on the user's own
     Java (GA, free).
3. **Choose the version.**
   - MVP: pick a branch/tag or type a commit.
   - GA: the version picker *suggests* a version from dump evidence (best effort, with reason and confidence) or from
     the tag nearest before the capture time.
4. **Save as Source profile.**
5. **Analyse.** Clone runs in parallel with indexing. Repos are never built or executed, Git hooks never run, and
   submodules aren't fetched.

### J3 — Analysis progress
1. Stages with honest estimates: *Reading dump → Indexing objects → Finding what holds memory → Reading your code →
   Matching heap to code → Running checks → (AI review)*.
2. Leaving the screen is allowed; an OS notification fires on completion.
3. **Early signals** appear as soon as they're known: crash site, biggest objects, heap used vs max.
4. Cancel is always available.
5. If resources run short mid-run: MVP stops cleanly with guidance; GA switches to disk-backed mode and says so.

### J4 — Reading the incident story (Overview)
1. Headline + severity + certainty (e.g. *High · Crash site: certain* or *Medium · Likely cause (AI assessment,
   medium confidence)*).
2. **What happened**, **Where** (code link or library), **Since when** (git blame, GA), **Likely owner**
   (CODEOWNERS/blame, GA), **Suggested next steps** (labelled suggestions with evidence) and **What to fix**.
3. Memory at a glance, top holders, "Whose data is this?".
4. Findings preview with assessment badges.
5. A Plain ↔ Expert toggle.

### J5 — Drilling into a finding in the IDE view
1. **Show in code** opens Finding detail: evidence on the left, the **Monaco code view** on the right at the line.
2. Gutter heap annotations (e.g. `▣ 2,491 live · 340 MB`), with hover detail and click-through to instances.
3. **Inline values** next to fields and frame locals, like a debugger.
4. **Peek retention path** inline, with each hop linking to its declaration.
5. **Go to definition / find references**, best effort with confidence labels. Unresolved targets say so, never a
   guessed location.
6. **Call stack pane** for crash-site and thread findings.

### J6 — AI chat (any connected AI)
1. Open the AI panel from any screen. The current context is attached as removable chips.
2. If AI is Off, the panel explains the four connection options (J1 step 4).
3. The first request in an analysis to any **non-local** destination opens the **egress preview** (§9.6). For an
   agent CLI, the preview names the tool and says *"runs your own Claude Code on this computer; its provider receives
   this payload"*.
4. Answers stream in. Every claim has citation chips. Claims without valid citations can't be produced: the answer
   schema requires them (§9.3).
5. Usage shows tokens and estimated cost for API paths, or *"uses your plan quota"* for agent CLIs.

### J7 — Generating a fix (fix diff GA; patch check + PR v1.1)
Unchanged from v0.1. **Suggest a fix** → Monaco diff → copy or save `.patch` (GA). Patch check and PR creation follow
in v1.1, with a final confirmation dialog before anything is pushed. Requires the **Full agent** capability tier
(FR-AI-18).

### J8 — Exporting a report or ticket
1. Formats: HTML (self-contained) and Markdown/ticket at MVP; PDF and SARIF at GA. Values CSV is available.
2. Audience presets: **Internal**, **Customer-safe** and **Executive summary**.
3. Preview, then save through the native dialog only.

### J9 — Using the app from your own agent (MCP)
1. Settings → **Connect your AI tools** shows ready-to-paste config for **Claude Code**, **Codex CLI**, **Cursor**,
   **VS Code/Copilot**, **Gemini CLI** and generic stdio. A **test connection** button is included.
2. The agent spawns `oomx mcp`, a thin proxy that talks to the **running app** over a per-user named pipe.
   - If the app isn't running, only read-only summaries of existing analyses are available.
3. **Per-session approval.** The app shows *"An AI tool on this computer wants to read your analyses (it says it is
   'Claude Code')."* It offers scopes: *Summaries + findings + code anchors* (default) or *+ redacted values* (raised
   per session).
   - The client name is shown as *self-declared*, because it can't be verified.
4. A setup-screen warning: *"Your agent may be able to run commands and edit files. Text from heap dumps is
   untrusted. By default we never send raw heap strings."*
5. Every MCP call is written to the Audit log.

### J10 — Comparing two dumps (GA; N-dump timeline v1.1)
Unchanged from v0.1: deltas, findings diff by fingerprint, and a plain summary.

### J11 — Re-opening and sharing
1. Recent analyses re-open in under 3 s.
2. **Sharing = an exported report.** Workspaces aren't shareable files (they hold personal data). A colleague opens
   the same dump in their own app.

### J12 — Connect or change AI (Settings → AI)
1. A list of connections, each showing its path (API key / local / agent CLI / MCP), endpoint, model mapping per
   task, **capability tier** and **quality badge** (*Tested* / *Compatible* / *Untested*).
2. **Add connection**: pick a provider or "Other OpenAI-compatible", paste the base URL and key, and run the probe.
3. **Agent CLIs** are detected automatically. The user enables one and the app runs a probe in its locked-down mode.
4. Pick a default connection per task (assessment, chat, fixes). Budget cap per analysis.
5. GA: an org policy may restrict choices (e.g. "only our Azure gateway" or "local only"). Locked options show a lock
   and the reason.

---

## 6. Functional requirements

### 6.1 Ingestion — dumps and sources (FR-ING)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-ING-01 | Open HPROF 1.0.1–1.0.3 with 4- and 8-byte identifiers, including heap-dump segments, via drag-drop, picker, recent list or CLI. | M | MVP |
| FR-ING-02 | Decompress `.gz`, and `.zip`/`.tar.gz` holding one dump, into the workspace (random access needs it). Check free disk first. Enforce zip-bomb size, ratio and entry limits. | M | MVP |
| FR-ING-03 | Validate before analysis; show size, JVM version, ID size, capture time and host/service hints. | M | MVP |
| FR-ING-04 | SHA-256 of the dump; re-opening reuses the workspace. | M | MVP |
| FR-ING-05 | **Local folder** source with Maven/Gradle module detection. | M | MVP |
| FR-ING-06 | **Git over HTTPS** with no auth or a PAT (gix), shallow by default. | M | MVP |
| FR-ING-07 | **Git over SSH** (agent or key file; host key confirmed on first use). | S | GA |
| FR-ING-08 | **Zip/tar source archive** with traversal, symlink and size checks. | M | MVP |
| FR-ING-09 | **Ref selection**: MVP = choose a branch/tag or type a commit. GA = full picker with dates. | M | MVP / GA |
| FR-ING-10 | **Multiple sources** per analysis with a visible priority order. | M | MVP |
| FR-ING-11 | **Suggest the deployed version** from dump evidence (manifest, `git.properties`, system properties, capture time vs tag dates). **Best effort**, with reason and confidence; never silent. | S | GA |
| FR-ING-12 | Dependency **source jars** from local Maven/Gradle caches. | S | GA |
| FR-ING-13 | **Decompile** library classes with Vineflower, run on the **user's installed Java 11+** (no bundled JRE). The jar is an optional signed download. Labelled "decompiled — may differ". **Free tier.** | S | GA |
| FR-ING-14 | **SVN** via the user's installed `svn` client; credentials in the keychain. | S | GA |
| FR-ING-15 | OAuth device-flow sign-in for GitHub / GitLab / Bitbucket / Azure DevOps. | S | GA |
| FR-ING-16 | Source jars from a configured remote Maven repository. | C | v1.1 |
| FR-ING-17 | **Source profiles** matched by service-name hints. | S | MVP |
| FR-ING-18 | Never execute anything from a source: no builds, hooks, submodule scripts or LFS by default. If the system-git fallback is used, run it with hardened flags (doc 03 v2 §2.2). | M | MVP |
| FR-ING-19 | Companion artefacts (GC logs, thread dumps, JFR, NMT, container limits). | C | v2 |
| FR-ING-20 | **Capture helper** commands in empty states and docs. | S | MVP |
| FR-ING-21 | **Detect and explain unsupported or damaged inputs**: OpenJ9 PHD ("not HPROF — use the IBM tooling or convert"), Android HPROF ("support planned"), truncated dumps (partial analysis with a warning), corrupt records. | M | MVP |

### 6.2 Analysis engine (FR-ENG) — our own `heap-core` (P1)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-ENG-01 | Single parse into a persistent workspace index: objects, classes, field layouts, strings, GC roots, stack traces + frame locals, **outbound and inbound** edges with field ids (doc 03 v2 §3.3). | M | MVP |
| FR-ENG-02 | Dominator tree and retained sizes; class-level aggregation. | M | MVP |
| FR-ENG-03 | Shortest GC-root paths, excluding weak/soft/phantom references by default; every hop shows its **field name** within 200 ms. | M | MVP |
| FR-ENG-04 | Decode primitives, Strings, boxed types, enums and common collections. | M | MVP |
| FR-ENG-05 | Thread stacks with **local variables per frame**. Thread names recovered from `java.lang.Thread.name` (including Thread subclasses — test defect DEF-002). | M | MVP |
| FR-ENG-06 | **Crash site** detection (`OutOfMemoryError.<init>` on a live stack) as ground truth. | M | MVP |
| FR-ENG-07 | Exact histogram and instance listing with value filters. | M | MVP |
| FR-ENG-08 | "Whose data is this?" with configurable identity patterns. | S | MVP |
| FR-ENG-09 | Resumable indexing. | S | GA |
| FR-ENG-10 | **Disk-backed mode** for object graphs larger than the RAM budget, chosen automatically and announced. | M | GA |
| FR-ENG-11 | Waste analysis: duplicate strings, empty/over-allocated collections, boxed primitives. | S | MVP |
| FR-ENG-12 | **Expert query language**: our own SQL-like syntax, with timeouts and a safe parser. No compatibility with any competitor's language. | C | GA |
| FR-ENG-13 | Heap-vs-limit context (max heap, container hints, Metaspace/direct-buffer hints). | S | GA |
| FR-ENG-14 | **Object size model.** Shallow sizes are computed from a documented model (compressed oops/class pointers, 8-byte alignment, JDK 24+ compact headers), auto-detected and user-overridable. Shown in Settings and in every export. | M | MVP |
| FR-ENG-15 | **RAM budget pre-check** (≤ 40 B/object, never above 70 % of physical RAM). MVP refuses over-budget dumps with exact guidance ("needs ≈ X GB RAM; run `oomx analyze` on a larger machine"). | M | MVP |
| FR-ENG-16 | Engine behind a `HeapEngine` interface, so the contingency sidecar (doc 03 v2 §9) can be swapped in without UI change. | M | MVP |

### 6.3 Detectors (FR-DET)

Detectors are written from a **founder-authored, generic specification of shapes**. All emit `Finding` + `Evidence` + `CodeAnchor`s + a fingerprint. Retained size across related
classes is **max, never sum**.

| ID | Detector | Shape | Pri | Rel |
|---|---|---|---|---|
| FR-DET-01 | Crash site / allocation in flight | OOM constructed on a live thread; names the allocating frame and the requested size | M | MVP |
| FR-DET-02 | Full buffering of large data | Large `byte[]`/`char[]`/`String` under `toByteArray`, `readAllBytes`, "get object as bytes" SDK calls; **fully materialised JDBC result sets** (absorbs former FR-DET-06) | M | MVP |
| FR-DET-03 | Per-key duplication | Instances ≫ distinct values of a key field | M | MVP |
| FR-DET-04 | Captured outer instance | Inner/anonymous classes keeping `this$0` alive | M | MVP |
| FR-DET-05 | Static holder / unbounded collection | Static or long-lived collections retaining more than a threshold with no bound in the declaration (absorbs former FR-DET-09) | M | MVP |
| FR-DET-06 | *Merged into FR-DET-02* | — | — | — |
| FR-DET-07 | Engine waste | Duplicate strings, empty collections, boxed primitives | M | MVP |
| FR-DET-08 | Client / factory churn | Near-equal counts of framework metadata objects → client rebuilt per call (HTTP clients, JSON mappers, gRPC channels) | M | MVP |
| FR-DET-09 | *Merged into FR-DET-05* | — | — | — |
| FR-DET-10 | ThreadLocal leak | Large values in `ThreadLocalMap` of pooled threads | M | MVP |
| FR-DET-11 | Classloader leak | — | S | GA |
| FR-DET-12 | Listener / observer leak | — | S | GA |
| FR-DET-13 | Finaliser backlog | — | C | GA |
| FR-DET-14 | Growth across dumps | — | S | v1.1 |
| FR-DET-15 | Detector SDK | — | C | v2 |
| FR-DET-16 | Detector isolation (a failing detector never aborts the analysis) | — | M | MVP |
| FR-DET-17 | Severity, plain summary and generic fix guidance with a before/after example **written by us** | — | M | MVP |

### 6.4 Code correlation and IDE view (FR-CODE)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-CODE-01 | tree-sitter index of Java + **our own resolver** for `extends`, imports, nested/anonymous classes and superclass fields (test defect DEF-001). Kotlin at GA, Scala v1.1. | M | MVP |
| FR-CODE-02 | Every heap class, field and frame gets a `CodeAnchor` with **confidence** and source (`repo` / `sourcejar` / `decompiled`), or is marked *unresolved*. Never a guessed location. | M | MVP |
| FR-CODE-03 | **Monaco code viewer**, read-only: file tree, tabs, breadcrumbs, minimap, find, cross-source search. | M | MVP |
| FR-CODE-04 | **Go to definition / find references**, **best effort** with confidence labels (syntax-level resolution, doc 05 03-4). | M | MVP |
| FR-CODE-05 | **Gutter heap annotations** (icon + text, not colour-only). | M | MVP |
| FR-CODE-06 | **Inline values** next to fields and frame locals; masked values stay masked. | M | MVP |
| FR-CODE-07 | **Peek retention path** inline. | M | MVP |
| FR-CODE-08 | **Call stack pane** with locals. | M | MVP |
| FR-CODE-09 | "Heap hot files" filter and scrollbar markers. | S | MVP |
| FR-CODE-10 | `git blame` hover and CODEOWNERS owner hint. | S | GA |
| FR-CODE-11 | "Open in my IDE" deep links (VS Code, IntelliJ, Eclipse). | S | MVP |
| FR-CODE-12 | Monaco diff view for proposed patches. | M | GA |
| FR-CODE-13 | Call-graph navigation (heuristic, labelled). | C | GA |
| FR-CODE-14 | Plain-language code lens. | S | GA |

### 6.5 Visual views (FR-VIEW)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-VIEW-01 | **Overview / Incident story** (J4). | M | MVP |
| FR-VIEW-02 | **Findings list**: severity, retained size, assessment, status; sort and filter. | M | MVP |
| FR-VIEW-03 | **Finding detail** tabs: Story · Evidence · Code · Retention · Values · Fix. | M | MVP |
| FR-VIEW-04 | **Retention graph** (React Flow + **dagre** layout): field names on edges, sizes on nodes, collapsing, "explain this hop", keyboard navigation, table alternative. | M | MVP |
| FR-VIEW-05 | **Dominator tree** (expandable, lazy). | M | MVP |
| FR-VIEW-06 | **Treemap and sunburst** (ECharts) with a table alternative. | S | GA |
| FR-VIEW-07 | **Threads & locals** (crash site pinned first). | M | MVP |
| FR-VIEW-08 | **Values table**, virtualised to 1M+ rows, CSV export. | M | MVP |
| FR-VIEW-09 | **Histogram** with package rollup. | M | MVP |
| FR-VIEW-10 | **Universal object inspector**, screen-independent, with a back-stack. | M | MVP |
| FR-VIEW-11 | **Compare two dumps**. | S | GA |
| FR-VIEW-12 | **Timeline of N dumps** and recurrence. | S | v1.1 |
| FR-VIEW-13 | Deep links to every view state. | S | MVP |
| FR-VIEW-14 | Global search (Ctrl-K). | S | GA |

### 6.6 Non-coder mode (FR-NC)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-NC-01 | **Plain / Expert** toggle, defaulted from onboarding. | M | MVP |
| FR-NC-02 | Plain mode: no raw object IDs, rounded numbers with comparisons, a sentence first on every screen. | M | MVP |
| FR-NC-03 | **Glossary tooltips** and a glossary page. | M | MVP |
| FR-NC-04 | **"Suggested next steps"** box. Deterministic rules use only facts the engine/code can show (e.g. a schedule found in code, crash-site certainty). Every item is labelled *suggestion* with its evidence. AI may add items, labelled *AI suggestion*. | M | MVP |
| FR-NC-05 | "Whose data is this?" card, with personal data masked. | S | MVP |
| FR-NC-06 | Customer-safe export preset. | M | MVP |
| FR-NC-07 | Guided tour (sample + first real analysis). | S | MVP |
| FR-NC-08 | Plain-mode copy at grade 9 or below (CI check). | S | GA |

### 6.7 AI — bring your own AI (FR-AI)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-AI-01 | AI modes: **Off** (default) · **Cloud (redacted)** · **Cloud (full values, per-analysis opt-in)** · **Local**. These apply to every connection. The product is fully useful with AI Off. | M | MVP |
| FR-AI-02 | **Connection path 1 — API key**, via our own adapters for three protocols: **Anthropic Messages**, **OpenAI-compatible** (OpenAI, Azure OpenAI with key auth, OpenRouter, Mistral, Groq, DeepSeek, LiteLLM/corporate gateways via base URL), **Gemini**. Anthropic + OpenAI + OpenAI-compatible at MVP; Gemini, Azure AD auth, Bedrock/Vertex (or via a gateway) at GA. | M | MVP / GA |
| FR-AI-03 | **Connection path 2 — Local model** via the OpenAI-compatible adapter on localhost (Ollama, LM Studio, llama.cpp server, vLLM). | M | MVP |
| FR-AI-04 | **Connection path 3 — Agent CLI with the user's subscription**: detect installed and logged-in **Claude Code** and **Codex CLI** (MVP), **Gemini CLI** (GA, after a spike). Invoke headless and **locked down** (§9.2, doc 03 v2 §4A.2): built-in tools disabled, only our MCP tools exposed, user's own MCP servers/plugins/hooks ignored, empty scratch working directory, turn and time caps, schema-validated final JSON. `bypassPermissions` / `danger-full-access` are prohibited. | M | MVP / GA |
| FR-AI-05 | **Connection path 4 — the user's own agent** drives the app over MCP (§6.10). | M | MVP |
| FR-AI-06 | The agent uses **typed tools only** (doc 03 v2 §4), served in-process (paths 1–2) or through our MCP server (path 3). No shell, filesystem or network tools from us. | M | MVP |
| FR-AI-07 | **Assessments** per finding: `likely-real` / `likely-by-design` / `needs-more-info`, with confidence and cited claims (§9.4). | M | MVP |
| FR-AI-08 | **Incident story enhancement** as validated claims rendered by our UI. | M | MVP |
| FR-AI-09 | **Chat** with context chips, streaming (where the path supports it), citations, and history per analysis (deletable). | M | MVP |
| FR-AI-10 | **Egress preview & consent** before the first non-local call per analysis, and whenever privacy level, connection or model changes (§9.6). | M | MVP |
| FR-AI-11 | **Cost display**: price-table estimate before running; live tokens and cost; per-analysis budget (default USD 2.00) with a hard stop. Agent CLIs show "uses your plan quota" and a turn/time cap instead. | M | MVP |
| FR-AI-12 | **Model mapping per task** (assessment, chat, summary, fix) per connection. Model IDs are always config, never hard-coded; defaults are refreshed per release. | M | MVP |
| FR-AI-13 | **Schema-enforced claims**: every answer is `claims[] {text, kind: observed/inferred, citations[] (min 1)}`. Citations are validated mechanically (ids exist; file:line exists at the commit; numbers match the engine). Invalid claims are rejected and repaired once, never silently stripped from prose. | M | MVP |
| FR-AI-14 | AI output is labelled "AI-generated" everywhere, including exports, with the connection and model named. | M | MVP |
| FR-AI-15 | **Fix diffs** (requires the Full agent tier). | S | GA |
| FR-AI-16 | Patch verification (static). | S | v1.1 |
| FR-AI-17 | Regression test suggestion. | C | v1.1 |
| FR-AI-18 | **Capability probe and tiers**: a 30-second probe on first use classifies a connection as *Full agent* (tool calling + JSON schema + ≥ 64k context), *Single-shot* (JSON only) or *Chat only*. Features degrade accordingly (doc 03 v2 §4A.3). | M | MVP |
| FR-AI-19 | **Quality badges**: *Tested* (accuracy published from our held-out corpus), *Compatible* (passes the probe) or *Untested*. Shown in Settings and next to every assessment. | S | MVP |
| FR-AI-20 | **Org AI policy** (in the policy file): allowed paths, providers and endpoints; maximum privacy level; disable agent-CLI path. | S | GA |
| FR-AI-21 | Bundled AI credits (vendor-billed). | C | v1.1 (Q6) |

### 6.8 Fix and PR workflow (FR-FIX)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-FIX-01 | Deterministic fix guidance + before/after example on every finding (no AI needed). | M | MVP |
| FR-FIX-02 | Copy or save the patch for AI-proposed fixes. | S | GA |
| FR-FIX-03 | Create a PR/MR on a new branch with a confirmation dialog; never pushes to existing branches. | S | v1.1 |
| FR-FIX-04 | PR body: redacted summary, evidence table, no local paths. | S | v1.1 |

### 6.9 Reports and exports (FR-RPT)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-RPT-01 | Self-contained **HTML report**, sanitised (DOMPurify), CSP-locked, no external resources. | M | MVP |
| FR-RPT-02 | **Markdown / ticket** export (Jira, GitHub, ADO, Linear flavours). | M | MVP |
| FR-RPT-03 | **Values CSV** (redaction applied). | M | MVP |
| FR-RPT-04 | Audience presets. | M | MVP |
| FR-RPT-05 | **PDF**. | S | GA |
| FR-RPT-06 | **SARIF**. | S | GA |
| FR-RPT-07 | Report branding. | C | GA (Pro) |
| FR-RPT-08 | Direct ticket creation via APIs. | C | v1.1 |
| FR-RPT-09 | All exports through the native Save dialog only. | M | MVP |
| FR-RPT-10 | Every export records engine version, detector version and size model (reproducibility). | M | MVP |

### 6.10 MCP server (FR-MCP)

Process model (doc 03 v2 §5): `oomx mcp` (stdio, spawned by the client) is a **thin proxy** to the running app over a
per-user named pipe.

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-MCP-01 | stdio MCP server, read-only, from the same binary (rmcp). | M | MVP |
| FR-MCP-02 | **Per-session approval** in the running app. The client name is shown as self-declared, because it can be spoofed. Approval is bound to that session, not remembered by name. | M | MVP |
| FR-MCP-03 | **Default scope = summaries + findings + code anchors, with no raw heap strings** (hashes/categories only). *Redacted values* scope is raised per session. Full values never via MCP unless org policy allows. | M | MVP |
| FR-MCP-04 | Heap-derived text, when allowed, is returned in typed, labelled data fields: length-capped, control characters stripped. | M | MVP |
| FR-MCP-05 | Every call is audited (session, declared client, tool, args, bytes, scope). | M | MVP |
| FR-MCP-06 | App not running: read-only summaries from existing workspaces only. | M | MVP |
| FR-MCP-07 | Setup snippets + test button for Claude Code, Codex CLI, Cursor, VS Code/Copilot, Gemini CLI and generic stdio. A warning that MCP output enters an agent that may have shell/write access. | M | MVP |
| FR-MCP-08 | `open_dump` restricted to user-configured allowed folders, with in-app approval otherwise. | S | GA |
| FR-MCP-09 | Streamable HTTP transport (with browser mode: loopback, header token, Host/Origin checks). | C | GA |
| FR-MCP-10 | Write tools (`set_finding_status`, `propose_patch`) behind per-session opt-in. | C | v1.1 |

**MCP tools**

| Tool | Purpose | Rel |
|---|---|---|
| `list_analyses` | Recent analyses (service, date, severity) | MVP |
| `get_incident_summary(id)` | Story as validated claims with citations | MVP |
| `list_findings(id, min_severity?)` | Findings, assessments, fingerprints | MVP |
| `get_finding(id, finding_id)` | Evidence (scope-filtered), anchors, fix guidance | MVP |
| `get_retention_path(id, object_id)` | Path to GC root with field names and anchors | MVP |
| `get_thread_stack(id, thread?)` | Crash-site/thread frames with anchors (locals scope-filtered) | MVP |
| `read_code(id, file, start, end)` | Lines from indexed sources only | MVP |
| `search_code(id, query)` | Symbol/text search in indexed sources | MVP |
| `get_histogram`, `get_dominator_children`, `explain_term` | Expert data, glossary | GA |
| `get_value_distribution`, `get_instances` | Values (redacted scope only) | GA |
| `open_dump`, `get_analysis_status` | Start analyses from an agent (allowed folders) | GA |
| `compare_dumps(id_a, id_b)` | Deltas + findings diff | GA |

**Resources:** `oom://analyses`, `oom://analysis/{id}/summary`, `oom://analysis/{id}/findings/{fid}`, `oom://glossary`.
**Prompts:** `investigate-oom`, `write-incident-ticket`, `propose-fix` (GA).

### 6.11 CLI and CI (FR-CLI)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-CLI-01 | `oomx analyze <dump> [--source …] [--ref …] --format json|md|html` → workspace + report. | M | MVP |
| FR-CLI-02 | `--format sarif`, `--fail-on <severity>`, `--baseline`. | S | GA |
| FR-CLI-03 | Headless. **Windows at MVP; Linux at GA**, so large dumps can be analysed where they live; the desktop opens the resulting report/workspace. | M | MVP / GA |
| FR-CLI-04 | `oomx mcp`. | M | MVP |
| FR-CLI-05 | `oomx purge`, `oomx workspaces list`. | S | MVP |
| FR-CLI-06 | AI in the CLI only with `--ai <connection>` plus a policy file permitting egress. | S | GA |

### 6.12 Settings (FR-SET)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-SET-01 | Privacy: AI mode, redaction level, custom redaction rules, masking categories. | M | MVP |
| FR-SET-02 | **AI connections** (J12): paths, endpoints, keys (keychain), detected CLIs, model per task, budget, tier and badge. | M | MVP |
| FR-SET-03 | Sources: profiles, credentials (keychain). | M | MVP |
| FR-SET-04 | Storage: location, usage, auto-purge (default 30 days), encryption at rest, secure delete. | M | MVP |
| FR-SET-05 | Appearance. | S | MVP |
| FR-SET-06 | Detector thresholds, identity patterns, size-model override (Expert). | S | GA |
| FR-SET-07 | **Org policy file** that locks settings, including the AI policy (FR-AI-20). | S | GA |
| FR-SET-08 | Telemetry off by default; "show exactly what is sent". | M | MVP |

### 6.13 Licensing and activation (FR-LIC)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-LIC-01 | Beta: no activation; fixed expiry with a 30-day warning. | M | MVP |
| FR-LIC-02 | Community: no account, no activation. | M | GA |
| FR-LIC-03 | Pro/Team key activation: sends licence key + random install id only. | M | GA |
| FR-LIC-04 | **Offline activation** (signed licence file), available to **Team** at GA. | M | GA |
| FR-LIC-05 | 14-day Pro trial, no card. | S | GA |
| FR-LIC-06 | 30-day grace if the licence server is unreachable. | M | GA |
| FR-LIC-07 | Seat portal. | S | v1.1 |

### 6.14 Updates and installation (FR-UPD)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-UPD-01 | Signed auto-update (tauri-plugin-updater) with auto / notify / off. The update-signing key is held offline/HSM with a rotation plan. | M | MVP |
| FR-UPD-02 | Release notes; rollback to previous version. | S | GA |
| FR-UPD-03 | Enterprise: **silent NSIS install** (`/S`), updates disabled by policy, offline update packages. *No MSI* (WiX licence terms, doc 07); revisit only on customer demand. | S | GA |
| FR-UPD-04 | Per-user install, no admin. | M | MVP |
| FR-UPD-05 | Optional components (decompiler jar, grammars) downloaded on demand, signed and verified. | S | GA |

### 6.15 Security and privacy — functional (FR-SEC)

| ID | Requirement | Pri | Rel |
|---|---|---|---|
| FR-SEC-01 | **Redaction engine** (field-name rules, secret/PII patterns incl. tokens, JWTs, card/IBAN/SSN/email/phone, entropy) applied before **any** AI, MCP or export egress. | M | MVP |
| FR-SEC-02 | **UI masking of classified secrets/personal data only**, with click-to-reveal (audited). Ordinary values stay visible, because decoded values are the product's value. Org policy can mask all. | M | MVP |
| FR-SEC-03 | **Audit log** of every egress (AI per connection, MCP, export, PR). | M | MVP |
| FR-SEC-04 | **Egress preview** with the exact payload (§9.6). | M | MVP |
| FR-SEC-05 | Workspaces in the user-profile app-data dir with ACLs, **never next to the dump**. | M | MVP |
| FR-SEC-06 | Encryption at rest (age): optional at MVP, **default at GA**. | S | MVP / GA |
| FR-SEC-07 | Auto-purge and **secure delete analysis**. | M | MVP |
| FR-SEC-08 | **Offline mode** switch blocking all network, with a status badge. | M | MVP |
| FR-SEC-09 | Security page: SBOM, provenance, list of network destinations (including configured AI endpoints). | S | GA |
| FR-SEC-10 | **No listening network port by default**: UI ↔ core over Tauri IPC; MCP over stdio + named pipe. | M | MVP |
| FR-SEC-11 | AI-rendered content: markdown without raw HTML; remote images/links stripped; CSP `default-src 'self'`. | M | MVP |
| FR-SEC-12 | Crash reporting: none at MVP; GA opt-in, stack-only, no memory contents, scrubbed. | M | MVP / GA |

---

## 7. Non-functional requirements

### 7.1 Performance (replaces v0.1; from doc 03 v2 §7)
Reference machine: 8 cores, 32 GB RAM, NVMe. Measured on the synthetic corpus; oracles are MAT and `jcmd`.

| ID | Requirement |
|---|---|
| NFR-PERF-01 | Parse + index + dominators **≤ 2.5 s per million objects** (1 GB ≈ 15–25 M objects → ≤ 60 s; 5 GB → ≤ 5 min). |
| NFR-PERF-02 | Peak memory **≤ 40 B per object**, never above **70 % of physical RAM**. Over budget: refuse with guidance (MVP), disk-backed (GA). |
| NFR-PERF-03 | UI interactions after indexing **< 200 ms p95**, including retention paths *with field names*. (Prototype baseline: 16 s on 1 GB.) |
| NFR-PERF-04 | Re-open **< 3 s**. |
| NFR-PERF-05 | Code index of a 1M-LOC repo **< 60 s** (clone excluded). |
| NFR-PERF-06 | Crash-site early signal **< 20 s** on a 5 GB dump. |
| NFR-PERF-07 | Cold start < 2 s; idle RAM < 200 MB. |
| NFR-PERF-08 | AI assessment pass p90 < 3 min on Full-agent API connections. Cost reported per connection from the price table (no fixed $ target, since providers differ). |
| NFR-PERF-09 | Correctness: histogram exact vs `jcmd GC.class_histogram`; retained sizes within **±2 % of MAT** on ≥ 90 % of corpus dumps. |

### 7.2 Scalability
- NFR-SCAL-01: **Supported dump sizes.**
  - MVP: graphs within the RAM budget (≈ 10 GB dumps on 32 GB; ≈ 3–4 GB on 8 GB laptops).
  - GA: **20 GB on ≥ 64 GB machines or via the Linux CLI**, plus disk-backed mode; best effort on laptops.
  - Free disk ≥ 2× the dump for compressed inputs.
- NFR-SCAL-02: Values tables virtualised for ≥ 10 M rows.
- NFR-SCAL-03: Up to 10 sources and 5 M LOC per analysis.
- NFR-SCAL-04: 100 stored analyses listed in < 500 ms.
- NFR-SCAL-05: One indexing job at a time by default (queue), 2 on ≥ 32 GB.

### 7.3 Reliability
- NFR-REL-01: Crash-free sessions ≥ 99 % at beta and ≥ 99.5 % at GA (measured from beta-partner reports and opt-in data).
- NFR-REL-02: Malformed or truncated dumps → partial result or a clear error, never a hang. Parser fuzzed in CI
  (seed corpus: the 11 malformed inputs in `testing/`).
- NFR-REL-03: No orphaned processes after exit, including spawned agent CLIs.
- NFR-REL-04: AI or detector failure never loses deterministic results.
- NFR-REL-05: Versioned workspace format with migration.

### 7.4 Accessibility
- NFR-A11Y-01: **WCAG 2.2 AA for core flows at MVP** (Home, New analysis, Overview, Findings, Detail, Export,
  Settings). **Full AA including code view and graph at GA**; VPAT published at GA.
- NFR-A11Y-02: Full keyboard operation (graph arrow-key traversal at GA).
- NFR-A11Y-03: Every chart has an equivalent table.
- NFR-A11Y-04: Text + icon, never colour alone; contrast ≥ 4.5:1.
- NFR-A11Y-05: Screen-reader labels for gutter annotations.
- NFR-A11Y-06: Reduced motion; 200 % text scaling.

### 7.5 Internationalisation readiness
Unchanged: externalised strings (i18next), locale formats, +40 % string tolerance, English only at MVP/GA, AI answers
in the UI language at v1.1.

### 7.6 Offline operation
- NFR-OFF-01: Every non-AI, non-remote feature works with no network (no CDN, bundled fonts).
- NFR-OFF-02: Local-model AI works fully offline.
- NFR-OFF-03: Air-gapped bundle: WebView2 fixed runtime (subject to Microsoft redistribution terms) + decompiler jar.

### 7.7 Supported platforms and hardware

| Item | MVP | GA | v1.1 |
|---|---|---|---|
| Windows 10 22H2+ / 11, x64 (desktop + CLI) | ✓ | ✓ | ✓ |
| Linux headless CLI (x64) | — | ✓ | ✓ |
| macOS desktop (notarised) | — | if ≥ 3 design partners need it (Q8) | ✓ |
| Linux desktop, Windows ARM64 | — | — | ✓ |
| Minimum hardware | 4 cores, 8 GB RAM (dumps up to ≈ 3–4 GB), SSD | | |
| Recommended | 8 cores, 32 GB RAM, NVMe | | |

### 7.8 Installer size
- NFR-SIZE-01: Base NSIS installer ≤ 25 MB.
- NFR-SIZE-02: Decompiler component ≤ 10 MB (jar only; uses the user's Java).
- NFR-SIZE-03: Sample dump downloaded on demand.

### 7.9 Privacy and security — every prototype finding mapped to a preventive requirement

| Finding | Prevented by | Verification |
|---|---|---|
| **S1** AI subprocess not sandboxed | NFR-SEC-01: API paths run in-process with typed tools only. **Agent-CLI path (FR-AI-04)** uses a fixed, reviewed, locked-down invocation per CLI. Claude Code: `--bare --tools "" --strict-mcp-config --mcp-config <ours>`. Codex: `--sandbox read-only` + isolated config. Both use an empty scratch dir and turn/time caps. `bypassPermissions`/`danger-full-access` are banned by a unit test on the command builder. | Command-builder tests; red-team prompts in each CLI cannot run shell or read outside the scratch dir |
| **S2** Prompt injection from heap content | NFR-SEC-02: heap strings in typed fields, capped and stripped. Assessment changes may cite only code/engine evidence. MCP default scope has no raw heap strings. Injection corpus (incl. verdict-manipulation strings) in CI for every *Tested* connection. | Injection suite: zero tool misuse, zero assessment flips caused by heap text |
| **S3** CSRF / DNS rebinding on localhost API | NFR-SEC-03: **no listening port by default** (Tauri IPC). Browser mode (GA): loopback, header token, Host/Origin allow-list, JSON content type. | Hostile-origin + rebinding tests in browser mode; port scan shows nothing by default |
| **S4** Arbitrary file write | NFR-SEC-04: no API accepts a write path; native Save dialog only. | Contract test |
| **S5** Unsafe deserialisation | NFR-SEC-05: data formats only; workspace manifest HMAC; workspaces not beside the dump. | Tamper test |
| **S6** XSS | NFR-SEC-06: React escaping; lint bans `dangerouslySetInnerHTML`; Trusted Types. | XSS payload corpus across all screens |
| **S7** AI HTML rendered same-origin | NFR-SEC-07: AI returns schema JSON only; markdown without raw HTML; exports sanitised and previewed in a sandboxed iframe. | `<script>`/`onerror` render as text |
| **S8** Arbitrary path access / exhaustion | NFR-SEC-08: dumps only via picker/drop/CLI/MCP allowed folders; RAM/disk pre-checks; job queue. | Queue and pre-check tests |
| **S9** Information disclosure | NFR-SEC-09: error codes + correlation id; details only in local scrubbed logs; no LAN binding. | Forced-error test |
| **S10** Supply chain | NFR-SEC-10: no runtime CDN; **own engine built from our source**; signed installers/updates; SBOM; cargo-deny licence + advisory gates; pinned lockfiles. | CI gates |
| **S11** Sensitive sidecars | NFR-SEC-11: workspace dir only, encryption, purge, secure delete; AI evidence never persisted unencrypted. | "Dump folder unchanged" test |
| **S12** Wrong key in AI evidence | NFR-SEC-12: evidence built from typed Rust structs; schema contract tests. | Golden tests |
| **S13** Unconsented PII egress to an LLM (doc 05) | NFR-SEC-16: egress preview + consent per analysis, per connection, per privacy level; audit of every call; redaction before egress; org AI policy (GA). | No network call to any AI endpoint before consent (proxy-capture test) |

Additional:
- NFR-SEC-13: External pen test before GA.
- NFR-SEC-14: Disclosure policy, `security.txt`, Critical patches within 7 days.
- NFR-SEC-15: Credentials only in the OS keychain.
- NFR-SEC-17: Update-signing key custody (offline/HSM, rotation, two-person release).
- NFR-SEC-18: Threat model published. Encryption at rest protects lost disks, backups and other OS users, not
  same-user malware.

### 7.10 Compliance
- NFR-COMP-01 **GDPR data minimisation.** The vendor receives **minimal personal data** (licence key, install id, IP
  address) for licensing and updates only, plus opt-in telemetry. Never dumps or their content. This is described in
  the privacy notice (§18).
- NFR-COMP-02: For AI the **customer** chooses the provider and is controller; the product supplies redaction,
  preview, audit and policy to support their DPIA.
- NFR-COMP-03: Retention: auto-purge, secure delete, audit-log export.
- NFR-COMP-04: Bundled AI credits (v1.1+) would make us a processor → DPA, sub-processor list, EU routing.
- NFR-COMP-05: **Assurance pack first**: security whitepaper, SBOM, pen-test summary and a secure-SDLC mapping (NIST
  SSDF) at GA. SOC 2 applies to the future vendor-operated or Team-server context (Type I with v2).
- NFR-COMP-06: AI transparency (FR-AI-14).
- NFR-COMP-07: **Licence compliance**: permissive-only shipped dependencies (P3), `THIRD_PARTY_NOTICES` in-app,
  SBOM per release (doc 07 §7).
- NFR-COMP-08: Export-control check for encryption features before GA distribution.

---

## 8. UX principles and screen inventory

### 8.1 UX principles
1. **Answer first, evidence one click away.**
2. **Our code, our words.**
3. **Two modes, one product**: same facts, different depth.
4. **Honest about uncertainty**: "unresolved", "decompiled", "needs more info", "AI assessment", "not in the dump —
   capture again with `jcmd`".
5. **Nothing leaves without a preview**, whichever AI is connected.
6. **Everything is clickable.**
7. **Calm under pressure.**

### 8.2 Plain-language vs Expert mode
Unchanged from v0.1, with one exception: Expert nav adds Query at GA only.

| Aspect | Plain | Expert |
|---|---|---|
| Overview | Story first, "Suggested next steps" | Heap stats, top dominators, crash stack first |
| Numbers | Rounded with comparisons | Exact bytes, %, counts |
| Terms | Tooltips on; simpler labels | Standard terms |
| Object IDs | Hidden | Shown |
| Nav | Overview, Findings, Code, Reports, AI | + Dominators, Histogram, Threads, Compare (GA), Query (GA) |
| Code view | Code lens (GA) | Gutter numbers, inline values, peek |

### 8.3 Glossary approach
As in v0.1, with these changes:
- "Verdict" is replaced by **"AI assessment"**: *"The AI's opinion, after reading your code, on whether a finding is a
  real problem. It's a suggestion, not a fact."*
- **"Capability tier"** is added: *"How much this AI can do here: investigate with tools, answer once, or chat only."*

Other entries: Heap dump, OutOfMemoryError, Shallow size, Retained size, Dominator, GC root, Retention path, Static
field, Leak and Crash site keep their one-sentence tooltips from v0.1.

### 8.4 Screen inventory

| ID | Screen | Purpose | Primary user | Key elements | Empty / error states |
|---|---|---|---|---|---|
| SCR-01 | Welcome & onboarding | Role, AI connection, privacy promises | All | Role picker, **Connect your AI** (detected CLIs, local servers, API key, MCP), sample (download), telemetry | Offline: cloud options hidden, "set up later" |
| SCR-02 | Home | Start or resume | All | Open dump CTA, drop zone, recent analyses, profiles | "How do I get a heap dump?" commands |
| SCR-03 | New analysis | Dump + sources + ref | All | Dump card, input-format verdict, RAM pre-check, Add source, ref selector (picker at GA) | Not HPROF / PHD / Android / truncated (FR-ING-21); over RAM budget (FR-ENG-15); auth failure |
| SCR-04 | Progress | Stages, early signals | All | Stages, ETA, early signals, cancel | Low disk; partial-results offer |
| SCR-05 | Overview / Incident story | What happened, what next | P2, P3, P4 | Headline, severity, certainty, story, suggested next steps, gauge, whose data, findings | No findings: top holders + next steps |
| SCR-06 | Findings list | Triage | P1, P2 | Severity, title, retained, assessment, status | Reset filters |
| SCR-07 | Finding detail | One issue | P1 | Tabs, IDE pane, AI panel | Unresolved code: add source / decompile (GA) |
| SCR-08 | Code (IDE) | Sources with heap facts | P1 | Tree, tabs, Monaco, gutter, inline values, peek, call stack, confidence labels | No sources; decompiled banner |
| SCR-09 | Retention graph | Why it's kept alive | P1, P2 | React Flow + dagre graph, table view | Weak-only path message |
| SCR-10 | Dominators | Who owns memory | P1 | Tree (MVP), treemap/sunburst (GA) | — |
| SCR-11 | Threads & locals | Crash site | P1, P2 | Crash first, frames, locals + sizes | No stack records message |
| SCR-12 | Values / inspector | Real data | P1, P3 | Virtualised table, masking, CSV, inspector drawer | All masked: policy explanation |
| SCR-13 | Histogram | Counts and sizes | P1 | Search, rollup | — |
| SCR-14 | Compare / Timeline | Growth | P1, P4 | GA / v1.1 | Mismatched services warning |
| SCR-15 | AI panel | Chat and AI actions | All | Connection + model shown, tier badge, chips, citations, cost or quota | AI off: four options; connection error: retry/switch; budget hit |
| SCR-16 | Egress preview dialog | Consent | All | **Destination per connection** (API host, localhost, "your Claude Code / Codex CLI → its provider"), model, privacy level, payload viewer, estimate | — |
| SCR-17 | Export | Reports, tickets | P2, P3 | Format, audience, preview | — |
| SCR-18 | Settings | All settings | All | Sections per FR-SET | Policy-locked items |
| SCR-19 | Audit log | Prove egress | P6 | Events by connection/MCP session/export | "Nothing has left this computer." |
| SCR-20 | Connect AI tools (MCP) | Agents drive us | P5 | Snippets (Claude Code, Codex, Cursor, Copilot, Gemini CLI), test, active sessions + revoke, risk note | — |
| SCR-21 | Query (Expert) | Ad-hoc queries | P1 | Own syntax, timeouts | GA |
| SCR-22 | Fix / diff | Review patch | P1 | Monaco diff, copy/save, (v1.1) patch check, PR | GA |
| SCR-23 | AI connections | Manage BYO AI (J12) | All | Connections list, add, probe, tier, quality badge, model per task, budget, default per task | Probe failed: what's missing, which features are off |

### 8.5 Wireframes

**SCR-05 Overview / Incident story (Plain-language mode)**

```
┌─────────────────────────────────────────────────────────────────────────────────────────────┐
│ OOM Analyzer   orders-batch · java_pid1.hprof · 2.3 GB · 03:02 UTC            [Plain|Expert]│
│ Overview  Findings  Code  Reports              ⚲ Search    AI ◐ Claude Code (plan)  ⛭  ⤓   │
├─────────────────────────────────────────────────────────────────────────────────────────────┤
│  ● HIGH   A nightly export job loaded a whole customer report into memory at once.          │
│           Crash site: certain · AI assessment: likely real (high confidence)                │
│                                                                                             │
│  ┌ What happened ───────────────────────────────┐  ┌ Suggested next steps ───────────────┐ │
│  │ At 03:02 the job ReportExporter tried to     │  │ • Job runs again at 04:00           │ │
│  │ build a 512 MB byte array for one report.    │  │   (ReportJobs.java:31) — consider   │ │
│  │ Memory was already 78% full of HTTP clients  │  │   pausing it.          [suggestion] │ │
│  │ that were created again for every call.      │  │ • Fix: stream the export (F-1)      │ │
│  └──────────────────────────────────────────────┘  └─────────────────────────────────────┘ │
│  Where:  ReportExporter.java:142  [Show in code]       Version: v4.18.2 (selected by you)  │
│                                                                                             │
│  Memory at a glance                       ┌ Whose data is this? ──────────────────────┐    │
│  Used 3.9 of 4.0 GB ███████████████████░  │ tenant ●●●●● (masked)  ████████████ 61%    │    │
│  1. HTTP clients rebuilt   ███████  1.2 GB│ tenant ●●●●● (masked)  ███ 14%   [reveal]  │    │
│  2. Report buffer          ████     0.5 GB└───────────────────────────────────────────┘    │
│                                                                                             │
│  Findings (4)                                                                               │
│  ⚑ HIGH  Whole report read into memory     0.5 GB  Crash site — certain    [Open]          │
│  ● HIGH  HTTP client created on every call 1.2 GB  ✔ AI: likely real       [Open]          │
│  ● MED   Search cache has no size limit    0.3 GB  ? AI: needs more info   [Open]          │
│  ○ INFO  Duplicate strings                 61 MB   ≈ AI: likely by design  [Open]          │
│                                     [Create ticket ▾]  [Export report ▾]  [Ask AI]          │
└─────────────────────────────────────────────────────────────────────────────────────────────┘
```

**SCR-07 Finding detail with IDE code view** and **SCR-09 Retention graph**: unchanged from v0.1 except the badge text
(`✔ AI: likely real`) and the graph layout engine (dagre). The tenant/user values are masked when classified as
personal data.

**SCR-16 Egress preview: agent-CLI variant**

```
┌ Send to your Claude Code (runs on this computer → Anthropic) ? ─────────────────────────┐
│ Connection: Claude Code CLI (your plan) · locked-down mode · tier: Full agent           │
│ Privacy level: Redacted ▾                                                               │
│ What will be sent:  4 findings with evidence · up to 40 code snippets (≈1,900 lines)    │
│                     212 values shown · 37 masked · no local paths · no credentials      │
│ Limits: 12 turns · 5 min · uses your plan quota                                         │
│ [View exact payload]                [Use local model instead]  [Cancel]  [Send]         │
└─────────────────────────────────────────────────────────────────────────────────────────┘
```

---

## 9. AI behaviour specification

### 9.1 Role
The AI is a **bounded investigator and explainer** on top of deterministic results (P7). Facts come from the engine
and detectors. The AI assesses them against code, explains them and proposes fixes. The same rules apply to every
connection path (§6.7).

### 9.2 What the AI may and may not do

| May | May not |
|---|---|
| Call our typed tools (in-process, or via our MCP server for agent CLIs) with redaction applied | Use any shell, file, edit or network tool. For agent CLIs these are disabled by the locked-down invocation (FR-AI-04). |
| Read code only from indexed sources at the selected commit | Read files outside indexed sources (agent CLIs run in an empty scratch directory) |
| Produce assessments, narratives, answers and diffs as schema-valid claims | Change deterministic facts or override "Crash site — certain" |
| Suggest mitigations and tests (labelled AI suggestion) | Apply patches, push, open PRs or tickets without an explicit user click and confirmation |
| Use unredacted values only with a per-analysis full-values opt-in, or a local model | See values classified as credentials in any non-local mode |
| Return JSON with markdown text fields | Return HTML/scripts; embed remote images or links |
| Say "needs more info" | Make a claim without a valid citation (rejected by schema validation) |

### 9.3 Grounding and citation rules (schema-enforced)
1. Every answer is `claims[]`, each `{text, kind: observed|inferred, citations[] ≥ 1}`. Citations are evidence id,
   finding id, path id, frame, or `file:line@commit`.
2. Our validator checks each citation exists. Cited lines must exist at that commit, and quoted numbers must match the
   engine within rounding.
3. Invalid output → one repair round-trip → still invalid → "AI could not complete this step". We never silently
   delete sentences.
4. Retained sizes come from the engine only. The AI never computes or sums them.
5. Observed vs inferred is shown in the UI.
6. Citations to decompiled code are labelled.

### 9.4 Assessment definitions

| Label | Meaning | Shown as |
|---|---|---|
| **Crash site (deterministic)** | The OOM was thrown on this stack. A fact, not AI. | ⚑ Crash site — certain |
| `likely-real` | Code suggests the retention is unintended or unbounded and contributes materially. | ✔ AI: likely real |
| `likely-by-design` | Code suggests it's intentional and bounded (e.g. a cache with a max size/TTL). | ≈ AI: likely by design |
| `needs-more-info` | Evidence is insufficient; the AI lists what would decide it. | ? AI: needs more info |

Every assessment shows the connection + model and its quality badge (FR-AI-19).

### 9.5 Confidence display
- High (≥ 0.8), Medium (0.5–0.79), Low (< 0.5).
- Low-confidence `likely-real` is shown as `needs-more-info` with the AI's leaning noted.
- "Why" (2–4 cited claims) and "What would change my mind" are shown.
- Users can override an assessment; overrides are recorded locally.

### 9.6 Data-egress consent flow
Triggered before the first non-local call per analysis, and whenever the privacy level, connection or model changes.
Localhost connections skip the dialog but are still audited.

```
┌ Send data to OpenAI (api.openai.com)? ───────────────────────────────────────────────────┐
│ Connection: "OpenAI – work key" · model per task: assessment <model-A>, chat <model-B>  │
│ Privacy level: Redacted  ▾   (Summaries only · Redacted · Full values*)                  │
│ What will be sent:  4 findings with evidence · up to 40 code snippets (≈ 1,900 lines)    │
│                     212 values shown · 37 masked (emails 21, tokens 9, card-like 2, …)   │
│                     No local file paths · no credentials                                 │
│ Estimate (from price table): ~68k tokens in / ~6k out per pass · agent loops add turns   │
│ Budget for this analysis: $2.00                                                          │
│ [View exact payload]     ☐ Don't ask again for this analysis at this level              │
│                          [Use local model instead]   [Cancel]   [Send]                   │
└──────────────────────────────────────────────────────────────────────────────────────────┘
 * Full values: type the service name to confirm; this analysis only; can be disabled by policy.
```
Worked example of a cost estimate: at Anthropic's published Opus 5.5 price ($4 / $20 per million tokens), one
68k-in / 6k-out pass ≈ **$0.39**. Real cost depends on turns and caching, so the app always computes it from the
current price table.

### 9.7 Failure behaviour

| Failure | Behaviour |
|---|---|
| Provider unreachable / auth error | Deterministic results stay; "AI review unavailable — your results are complete without it"; retry / switch connection / local. |
| Agent CLI not logged in / outdated / flags unsupported | Probe fails with the exact fix ("run `claude` once to log in", "update Codex CLI to ≥ x"); the connection is disabled until fixed. |
| Agent CLI exceeds turn/time cap | Stopped; partial validated claims kept; a note is shown. |
| Budget reached | Stop gracefully; keep partial assessments. |
| Invalid / non-schema output | One repair attempt, then "could not complete". |
| Model too weak for the requested feature | Feature disabled with an explanation (tier). |
| Instruction-like text in heap strings | Proceed; flag the string as "contains instruction-like text"; it can't be cited as a reason for an assessment; audit note. |
| User cancels | Stop immediately; the agent-CLI process tree is killed. |

---

## 10. Success metrics / KPIs

**Measurement rules (doc 05 04-5):**
- The corpus is split into a **dev set** (used for tuning) and a **held-out set**. The held-out set is never used for
  tuning and is refreshed each release.
- Accuracy figures are quoted with **95 % confidence intervals**, and only once the held-out set has **≥ 50 labelled
  findings**.
- Comparisons with MAT use a published, reproducible method.
- Metrics from opt-in telemetry are **directional only**; usability and design-partner sessions are the primary source
  for TTRC.

| KPI | Definition | Beta target | GA target |
|---|---|---|---|
| TTRC | Median minutes from opening a dump to "root cause identified" (sessions) | ≤ 30 min | ≤ 15 min |
| TTRC, non-coder | P3 on corpus tasks, Plain mode | ≤ 45 min, 70 % success | ≤ 25 min, 80 % |
| Held-out top-3 recall | True root cause in the top 3 findings (AI off) | ≥ 70 % (with CI) | ≥ 85 % and above MAT Leak Suspects by a statistically significant margin |
| Assessment precision | % `likely-real` that are true causes/contributors, per *Tested* connection | ≥ 80 % | ≥ 90 % |
| Assessment recall | % true causes marked `likely-real` | ≥ 70 % | ≥ 80 % |
| Invalid citations shown | — | 0 | 0 |
| Code anchor precision | Class/field declarations (reported separately for methods and anonymous classes) | ≥ 90 % | ≥ 95 % |
| AI connected | % activated users with ≥ 1 AI connection; split by path (API / local / CLI / MCP) | track | track |
| Activation | % installs completing one analysis with sources within 7 days | ≥ 60 % (partners) | ≥ 35 % |
| Install → first finding | Median minutes | ≤ 15 | ≤ 10 |
| Retention | Another analysis within 90 days | ≥ 50 % | ≥ 40 % |
| MCP adoption | ≥ 1 MCP session | ≥ 20 % | ≥ 25 % |
| NPS (day 14) | — | ≥ 30 | ≥ 40 |
| Free → paid / Trial → paid | — | n/a | 2–4 % / ≥ 15 % |
| Crash-free sessions | — | ≥ 99 % | ≥ 99.5 % |
| Security | Open Critical/High | 0 | 0 (pen test passed) |

---

## 11. Release plan (from doc 03 v2 §9)

Team: 3 engineers (Rust engine · Rust platform/code-intel/AI · frontend) + founder. Start Nov 2026.

| Release | Timing | Audience |
|---|---|---|
| Phase 0 — Foundations | Nov–Dec 2026 | Internal |
| Phase 1 — Own engine (contingency gate ≈ week 14) | Jan–Mar 2027 | Internal |
| Phases 2–4 — Code + detectors, UI, AI + MCP | Feb–Jun 2027 | Internal + design-partner previews |
| **MVP — private beta** | **≈ Jun–Jul 2027** | 5–10 design partners, ~50 users |
| **v1.0 GA** | **≈ Dec 2027 – Jan 2028** | Public (Windows desktop + Linux CLI) |
| v1.1 | 2028 H1 | + macOS/Linux desktop, Pro depth, Team features |
| v2 | 2028 H2+ | Team/Enterprise server, beyond-heap |

### 11.1 MVP (private beta) — the cut scope
**In:**
- **Packaging**: Windows x64 signed **NSIS** installer, per-user, offline-capable, signed auto-update.
- **Engine (own)**: HPROF (+ gz/zip), persistent index, dominators, GC-root paths with field names, values, threads +
  locals, crash site, histogram, size model, RAM pre-check. Over-budget dumps are refused with guidance.
- **Inputs**: PHD, Android and truncated dumps detected and explained.
- **Sources**: local folder, Git HTTPS (PAT), zip; ref selection; multiple sources; source profiles. **Java** only.
- **Detectors (8)**: FR-DET-01, 02, 03, 04, 05, 07, 08, 10 (+ 16, 17).
- **UI**: Home, New analysis, Progress, Overview/story, Findings, Finding detail, Monaco code view (best-effort
  go-to-def), Retention graph, Dominator tree, Threads, Values + inspector, Histogram, Plain/Expert, glossary,
  Settings, AI connections, Audit log.
- **AI (bring your own)**:
  - Connections: Anthropic API, OpenAI API, any OpenAI-compatible endpoint (incl. local Ollama/LM Studio), **Claude
    Code CLI**, **Codex CLI**.
  - Behaviour: capability probe + tiers, quality badges, schema-enforced claims, redaction, egress preview,
    cost/quota display, assessments, story, chat.
- **MCP**: stdio proxy, per-session approval, default scope without raw heap strings, 8 read-only tools, audit.
- **Exports**: HTML, Markdown/ticket, Values CSV, audience presets.
- **CLI**: `analyze`, `mcp`, `purge` (Windows).
- **Security**: NFR-SEC-01…12, 15, 16, 17; WCAG AA for core flows.

**Out of MVP (deliberately):** disk-backed mode, SSH Git, OAuth, version suggestion, source jars, decompiler, SVN,
Kotlin/Scala, treemap/sunburst, compare, fix diffs, PR, PDF/SARIF, Gemini API/CLI, Azure AD/Bedrock/Vertex auth, org
policy file, licensing, browser mode/HTTP MCP, query language, Linux CLI, macOS.

**Beta exit criteria:**
- Held-out top-3 recall ≥ 70 % (with CI).
- Assessment precision ≥ 80 % on ≥ 1 Tested connection.
- NFR-PERF-01/02/03 met on the reference machine.
- Zero open Critical/High security defects.
- ≥ 3 design partners solve a real incident on their own machines.
- SUS ≥ 70.

### 11.2 v1.0 GA
MVP plus:
- **Engine and inputs**: disk-backed mode, Linux headless CLI; SSH Git, OAuth, version picker + suggestion, source
  jars, decompiler (free), SVN.
- **Languages and views**: Kotlin; treemap/sunburst; compare two dumps.
- **AI and exports**: fix diffs; PDF + SARIF + CI gating; Gemini API + Gemini CLI; Azure/Bedrock/Vertex auth.
- **Policy**: org policy file incl. AI policy; encryption at rest by default.
- **Code and search**: blame/owner hints; query language; global search.
- **Integration**: browser mode + HTTP MCP; extra MCP tools.
- **Commercial**: licensing (Community, Pro, Team-lite with offline activation).
- **Assurance**: external pen test; full WCAG AA + VPAT; macOS if Q8 triggers.

### 11.3 v1.1
- **Platforms**: macOS + Linux desktop, Windows ARM64.
- **Fix workflow**: patch verification, PR creation, direct ticket creation.
- **Multi-dump**: N-dump timeline + growth detector + recurrence fingerprints.
- **Sources and AI**: remote Maven source jars, MCP write tools (opt-in), regression-test suggestions, AI answers in
  the UI language, optional bundled AI credits (Q6).
- **Team**: seat portal, shared fingerprint library.

### 11.4 v2
Self-hosted Team/Enterprise server (SSO/SAML, RBAC, central policy, SOC 2 Type I), beyond-heap inputs, detector SDK,
sandboxed test execution, Android workflows, RTL languages.

---

## 12. Pricing and packaging

### 12.1 Competitive anchors
| Competitor | Price | Implication |
|---|---|---|
| Eclipse MAT, VisualVM, HeapLens | Free | The core job must be free. HeapLens already offers AI chat with BYO providers for free. |
| YourKit | ~$449–$713 / seat / yr | Pro must sit clearly below. |
| HeapHero / yCrash | Free tier; enterprise custom | Enterprise accepts custom pricing for on-prem + compliance. |
| AI developer tools | ~$10–40 / user / mo | The familiar band. |

### 12.2 Tiers (aligned with releases)

| | **Community** (free) | **Pro** | **Team** (GA-lite → full v1.1) | **Enterprise** (v2) |
|---|---|---|---|---|
| Price (to validate, §12.3) | $0 | $29/user/mo or $288/yr | $49/user/mo annual, min 5 | Custom (from ~$25k/yr) |
| Engine, detectors, all views, IDE view, Plain mode | ✓ | ✓ | ✓ | ✓ |
| Sources: folder, zip, Git, SVN, source jars, **decompiler** | ✓ | ✓ | ✓ | ✓ |
| **AI with the user's own AI** (API key, local, agent CLI, MCP): assessments, story, chat | ✓ | ✓ | ✓ | ✓ |
| HTML / Markdown / CSV reports | ✓ | ✓ | ✓ | ✓ |
| **GA Pro value**: AI fix diffs, compare dumps, PDF/SARIF/CI gating, branded reports | — | ✓ | ✓ | ✓ |
| v1.1 Pro value: patch check, PR creation, timeline + recurrence | — | ✓ | ✓ | ✓ |
| Org policy file (incl. AI policy), offline activation, audit export | — | — | ✓ (GA) | ✓ |
| Seat portal, shared fingerprint library | — | — | v1.1 | ✓ |
| Self-hosted server, SSO/SAML, RBAC, SLA | — | — | — | ✓ |
| Support | Community | Email (2 business days) | Priority | Dedicated |

**Rationale.** Free must beat the free incumbents on the *core* job, which includes the decompiler: library code is
where many real causes live. Money comes from fix-to-PR productivity (Pro), governance (Team) and the self-hosted
server (Enterprise). We never charge for AI usage. Users bring their own.

### 12.3 Pricing validation (before GA)
- 15–20 discovery interviews before Phase 3 (SRE, support, dev leads).
- Van Westendorp survey with design partners during beta.
- Adjust tiers before licensing ships.

---

## 13. Go-to-market suggestions (BA view)

1. **Launch narrative:** "Your heap dump, explained in your code, with the AI you already use, without the dump
   leaving your laptop." Before/after stories come **only from our synthetic corpus or partner-approved cases**. Any
   comparison with another tool cites a published benchmark.
2. **Channels:** Show HN, r/java, r/devops, r/sre; Java newsletters (Java Weekly, InfoQ, foojay.io); JUG talks;
   SREcon/KubeCon lightning talks; genuine Stack Overflow answers.
3. **AI-ecosystem distribution:** MCP registry listings, and setup guides for Claude Code, Codex, Cursor, Copilot and
   Gemini CLI. "Works with the AI you have" is a headline feature.
4. **Open-source decision after GA.** Option: open the engine (Apache-2.0 + DCO/CLA) for auditability once it is
   stable. No upstream fork to attribute.
5. **"OOM of the Week" content**: synthetic or partner-approved teardowns, each with a downloadable sample dump.
6. **Leak pattern library**: public page per detector.
7. **Design partners (beta):** 5–10 companies. Free Pro for 12 months; they run the metrics-only harness locally and
   opt in to telemetry. No dumps are ever collected.
8. **Security-first collateral:** whitepaper, data-flow diagram, SBOM, pen-test summary at GA.
9. **Self-serve first:** the Pro trial is offered at the "Suggest a fix" moment.

---

## 14. Risks and mitigations

| # | Risk | Type | Likelihood | Impact | Mitigation |
|---|---|---|---|---|---|
| R1 | Upstream HeapLens (ships weekly; AI, MCP, CLI, IntelliJ) closes the gap | Market | **High** | High | Moat = held-out accuracy corpus + published benchmarks, trust/security posture, works with any AI, non-coder UX; move fast |
| R2 | Naming / trademark | Legal | High if unchanged | High | Clearance before any public artefact (P9) |
| R3 | **Licence non-compliance in dependencies** | Legal | Med | Med | P3 allow-list in cargo-deny + JS check; generated notices; SBOM; lawyer review before GA (doc 07) |
| R4 | AI assessments wrong → trust erodes | Product | Med | High | Deterministic first; schema-enforced citations; per-connection quality badges; held-out precision gate |
| R5 | Corpus too small / overfitted | Product | High | High | Dev/held-out split, ≥ 50 labelled findings before quoting accuracy, partner-run harness |
| R6 | Enterprise security reviews block adoption | Market | Med | High | No default network port, offline mode, AI policy, audit, SBOM, pen test |
| R7 | Code-signing cost / SmartScreen reputation | Ops | Med | Med | Decide signing route in Phase 0; sign every beta build |
| R8 | Performance targets missed | Technical | Med | High | Per-object targets, contingency gate at week 14, honest size limits, Linux CLI for big dumps |
| R9 | WebView2 missing in locked-down Windows | Technical | Med | Med | Bootstrapper + fixed-runtime offline bundle |
| R10 | Malicious dumps/repos | Security | Low | High | Fuzzed Rust parser, no execution of repo content, archive limits |
| R11 | Users leak sensitive data to their AI | Security | Med | High | Redaction default, preview, credentials never sent, org AI policy |
| R12 | Decompiler needs Java on the user's machine | Technical | Med | Low | Optional; clear message; source jars first |
| R13 | Small team, wide scope | Delivery | High | High | Cut MVP (§11.1); Windows-only beta |
| R14 | Episodic usage → weak retention | Business | Med | Med | MCP + CI gating; fingerprint library; content |
| R15 | AI provider/CLI changes (pricing, flags, models retired) | Business/Tech | **High** | Med | Adapter per path, capability probe at runtime, model IDs in config, CLI version checks, contract tests per release |
| R17 | Single-maintainer upstream relicensing (affects only the contingency sidecar) | Legal | Low | Med | Own engine is the plan; sidecar pinned to an Apache-2.0 release; cut-over before GA |
| R18 | Provenance of AI-assisted code in our engine | Legal | Med | Med | Public-code filters on assistants, commit history, human authorship records, IP assignments |
| R19 | Product liability for wrong advice | Legal | Med | Med | EULA disclaimers; "suggestion/assessment" labelling; deterministic facts separated |
| R20 | Key-person risk (founder, Rust engine engineer) | Delivery | Med | High | Documentation, ADRs, pairing on engine |
| R21 | Agent-CLI path terms of use (subscription plans) change | Business | Med | Med | The user runs their own CLI under their own plan; we never proxy or resell; API-key and local paths always available |
| R22 | Export control for encryption features | Legal | Low | Med | Classification check before GA |

---

## 15. Dependencies and assumptions

**Dependencies**

| ID | Dependency | Notes |
|---|---|---|
| DEP-01 | **None for the core engine.** HeapLens, MAT, Shark and hprof-slurp are bench oracles only (P4). | Contingency sidecar: doc 03 v2 §9 |
| DEP-02 | Open-source stack per doc 03 v2 §2 / doc 07: **permissive-only, enforced by cargo-deny + JS licence check** | dagre (not elkjs); NSIS (not WiX) |
| DEP-03 | Vineflower jar + **user's installed Java 11+** (decompiler, GA) | No bundled JRE |
| DEP-04 | **User-supplied AI**: provider APIs (Anthropic, OpenAI, OpenAI-compatible, Gemini) and user-installed agent CLIs (Claude Code, Codex CLI, Gemini CLI) | We bundle none; per-release contract tests |
| DEP-05 | rmcp + MCP spec | Track spec versions |
| DEP-06 | Code-signing route (Azure Trusted Signing or OV) | Phase 0 decision |
| DEP-07 | **Synthetic corpus** (reproducer apps) + partner-run metrics-only harness | Phase 0 start; seeded from `testing/fixtures` |
| DEP-08 | Licensing/payments provider (merchant of record) | GA |
| DEP-09 | Git host APIs | v1.1 |
| DEP-10 | Trademark clearance | Phase 0, blocking |

**Assumptions**
- A1: Users can copy dumps to a workstation, or run the Linux CLI where the dump lives (GA).
- A2: Typical users have 16–32 GB RAM. Very large dumps go to bigger machines.
- A3: Most Java shops use Git; SVN demand is real but smaller.
- A4: The product delivers value without sources; sources raise quality.
- A5: Most users already have some AI (API key, plan or local). Many orgs accept cloud AI **with** redaction +
  preview; others use local models or AI Off.
- A6: Deterministic detectors cover most heap OOMs; AI improves precision and explanation.
- A7: The founder recruits 5–10 design partners before beta.
- A8: Doc 03 v2 estimates hold with 3 engineers.

---

## 16. Open questions and decisions

**Decided in v0.2**

| # | Topic | Decision |
|---|---|---|
| Q2 | Engine | **Own engine** (doc 03 v2, P1); contingency sidecar only via the week-14 gate |
| Q3 | Open source | Decide after GA (engine may be opened under Apache-2.0 + DCO/CLA) |
| Q4 | Git/SVN connectors | **Free** |
| Q5 | AI in Community | **Free with the user's own AI** (any path); Pro adds fix diffs etc. |
| Q7 | Default AI mode | Off; onboarding offers detected options |
| Q9 | Masking default | Mask classified secrets/personal data only |
| Q10 | Supported size | RAM-budget based (NFR-SCAL-01) |
| Q11 | Browser mode | App window by default; loopback browser mode at GA |
| Q13 | Encryption at rest | Optional at MVP; default at GA |
| Q15 | Corpus | Synthetic + partner-run harness; never collect dumps |
| Q18 | AI providers | **Bring your own AI**: four paths (§6.7) |

**Still open (founder)**

| # | Decision needed | Recommendation |
|---|---|---|
| Q1 | Final product + CLI name | Distinct name, no "lens"; trademark/domain/package checks before any public artefact |
| Q6 | Bundled AI credits | Not before v1.1, if at all |
| Q8 | macOS at GA | Yes if ≥ 3 design partners need it |
| Q12 | Signing route | Compare Azure Trusted Signing vs OV in Phase 0 |
| Q14 | Telemetry in beta | Opt-in; in-app feedback button |
| Q16 | Team edition shape | GA: policy file + offline activation; v1.1: shared fingerprints; v2: server |
| Q17 | Detector thresholds | Expert setting at GA |
| Q19 | Which agent CLIs to mark "Tested" at beta | Claude Code + Codex CLI, plus one OpenAI-compatible local model (Qwen3-Coder) |
| Q20 | Hiring | One strong Rust engine engineer first (critical path) |

---

## 17. Appendix — MVP user stories with acceptance criteria

**US-01 — Open a dump (P2).** *As an on-call SRE, I want to drop a heap dump onto the app so that analysis starts
without setup.*
- Given Home is open, When I drop a valid `.hprof`/`.hprof.gz`, Then New analysis shows size, JVM version, capture
  time and an enabled **Analyse** within 2 s.
- Given I drop an OpenJ9 PHD or Android HPROF, Then I see what it is, that it isn't supported yet, and what to do.
- Given the estimated object graph exceeds this machine's budget, Then I see the RAM needed and the CLI alternative
  before any work starts.
- Given I re-open an analysed dump, Then it opens in < 3 s.

**US-02 — Connect a Git repo at the deployed version (P1).** *As a developer, I want to connect our Git repo at the
deployed tag so that code links match the code that ran.*
- Given I paste an HTTPS URL and a token, When I connect, Then the token is stored only in the OS keychain and I can
  choose a branch/tag or type a commit.
- Given the repo contains hooks or build scripts, When cloned, Then none run.

**US-03 — Code from a folder or zip (P3).** Unchanged from v0.1: traversal/size rejection; resolved anchors.

**US-04 — Progress (P2).**
- Given a 5 GB dump, Then a crash-site early signal appears within 20 s.
- Given free disk is below the needed space, Then I see exact numbers before work starts.

**US-05 — Incident story (P2/P3).**
- Given a crash site, Then Plain mode shows headline, severity, "Crash site: certain", what happened, where, and
  "Suggested next steps" with each item labelled and evidenced.
- Given no detector fired, Then "No known leak pattern found" with the top 3 holders and next steps.

**US-06 — Finding to code (P1).**
- Given a resolved anchor, When I click "Show in code", Then the file opens at the line with gutter facts.
- Given a field declared on a superclass, Then the anchor points at the superclass declaration line (regression for
  DEF-001).
- Given a class only in a library without source, Then I see "No source — add library source (GA)", never a wrong
  location.

**US-07 — Peek retention (P1).** Given an annotated line, When I peek, Then GC root → … → object shows field names on
every hop within 200 ms.

**US-08 — Crash thread and locals (P1/P2).** Unchanged from v0.1, plus: thread names are correct for Thread subclasses
(DEF-002).

**US-09 — Whose data (P3).** Unchanged from v0.1 (masking + audited reveal).

**US-10 — Ask my AI with consent (P1).** *As a developer, I want to use the AI I already have, seeing exactly what is
sent.*
- Given a non-local connection and the first request in this analysis, When I press Send, Then the egress preview
  shows destination (including "your Claude Code → Anthropic" for CLIs), model, data categories, masked counts and an
  estimate (cost or plan quota). Nothing is sent until I confirm.
- Given an answer, Then every claim has a working citation. Invalid output is never shown as partial prose.
- Given the connection fails, Then deterministic results remain and I can retry, switch connection or use a local
  model.

**US-11 — AI assessment per finding (P1/P2).**
- Given AI review ran, Then each finding shows one assessment badge with confidence in words, the connection + model,
  and "Why" with ≥ 2 cited claims.
- Given a crash-site finding, Then it stays "Crash site — certain" regardless of AI output.

**US-12 — Ticket and customer-safe report (P2/P3).** Unchanged from v0.1.

**US-13 — Use findings from my agent via MCP (P5).**
- Given I added `oomx mcp` to Claude Code / Codex / Cursor, When it first calls a tool, Then the running app asks me to
  approve *this session*. The client name is labelled self-declared. Until approval, calls return "awaiting approval".
- Given default scope, When the agent requests finding details, Then no raw heap strings are returned, and the call
  appears in the Audit log.
- Given the app isn't running, Then only read-only summaries of existing analyses are available.

**US-14 — Purge (P6).** Unchanged from v0.1.

**US-15 — Offline (P6).** Unchanged from v0.1, plus: agent-CLI and cloud connections show "blocked by Offline mode";
local models keep working.

**US-16 — Use my Claude Code or Codex subscription (P1).** *As a developer with a Claude or ChatGPT plan but no API
key, I want the app to use my installed CLI so that I don't need another account.*
- Given Claude Code or Codex CLI is installed and logged in, When I open Settings → AI connections, Then it is listed
  as detected, and Enable runs a probe that reports its tier.
- Given the connection runs, Then the CLI starts with built-in tools disabled, only our MCP tools available, in an
  empty scratch directory, with turn/time caps. The command line is viewable in the audit log.
- Given the CLI isn't logged in or is too old, Then the probe fails with the exact fix and the connection stays off.

**US-17 — Use a local model (P6).** *As a security reviewer, I want AI with nothing leaving the machine.*
- Given Ollama or LM Studio is running on localhost, When I add it, Then the probe reports its tier, and Offline mode
  doesn't block it.
- Given its tier is Chat only, Then assessments are disabled with an explanation and chat still works.

---

## 18. Operational readiness (new in v0.2)

| Item | Requirement | When |
|---|---|---|
| **EULA / Terms** | Covers local processing; no warranty on AI suggestions; the user is responsible for their AI provider's terms; limitation of liability | Beta (beta agreement), GA (EULA) |
| **Privacy notice** | What the vendor receives (licence key, install id, IP, opt-in telemetry); never dumps or their content; AI data goes directly from the user's machine to the user's chosen provider | Beta |
| **Support model** | We never ask for dumps. Support uses a **diagnostic bundle** the user reviews before sending: app/engine versions, settings, logs scrubbed of values, finding metadata without values | Beta |
| **Internal data-handling policy** | If a customer sends a dump anyway: don't open it; delete it; confirm deletion in writing; log the event | Before beta |
| **Documentation** | User guide (Plain + Expert), capture guide, AI connection guides per path, MCP setup per agent, security whitepaper, threat model, troubleshooting | Beta (core), GA (full) |
| **Release process** | Two-person release sign-off; signing-key custody; SBOM + notices attached; rollback plan | Beta |
| **Incident response** | Vulnerability disclosure, `security.txt`, 7-day Critical patch SLA | Beta |
| **AI connection contract tests** | Per release: every *Tested* connection re-runs the probe + held-out subset; CLI flag changes caught before shipping | Beta |
