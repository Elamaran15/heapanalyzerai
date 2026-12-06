# Market Research — Java heap dump / OOM analysis tools (Oct 2026)

> **Update 2026-10-27:** corrections from doc 05 §4.2 apply. MAT is **EPL-2.0 (weak copyleft)**, not permissive.
> HeapLens also ships a standalone CLI/browser UI and IntelliJ plugin, so the gap is narrower than §1 states. "Verified
> root cause" should read "evidence-backed root cause". Tiers in §4 are superseded by PRD §12 (Git/SVN and BYO-key
> AI are free). The "open-core with Apache-2.0 engine" line assumed a fork; the engine is now our own (doc 03 v2).

> Method: web research on 2026-10-27 (the Perplexity connector available in this workspace only imports
> dashboards, so standard web search was used). Vendor blogs were treated as marketing claims; where something
> could not be verified it is marked *unverified*.

---

## 1. Landscape at a glance

| Tool | Type | Price | Strengths | Gaps that matter to us |
|---|---|---|---|---|
| **Eclipse MAT** (1.16.x, Jan 2025) | Desktop (Eclipse RCP), OSS | Free | De-facto standard; dominator tree, leak suspects, OQL, path-to-GC-roots, mature parser; moved to GitHub 2024 | Expert-only UX; no source-code correlation; no AI; desktop-only, needs big local heap; slow release cadence; can't run outside OSGi easily |
| **HeapLens** ([sachinkg12/heaplens](https://github.com/sachinkg12/heaplens)) | VS Code / IntelliJ ext + CLI, **Apache-2.0**, Rust engine | Free | Very fast Rust engine (claims ~1 s for 1.5 GB, ~10 s for 14.8 GB on M2 Max); HeapQL; compare + timeline; source nav incl. Maven/Gradle source jars + CFR decompile; AI chat with 10 providers incl. Ollama; consent-gated "Fix with AI"; **MCP mode** | Small project (~35 stars); lives *inside an IDE*; AI explains heap metadata, does not verify against code paths or produce a root-cause verdict; no repo ingestion from Git/SVN; not built for non-developers/ops |
| **HeapHero** (Tier1app / yCrash) | SaaS + desktop + on-prem | Free tier; Enterprise "contact vendor" | Web reports, REST API, data masking/sanitisation, "ML-based" suggestions (vendor claim) | Upload-to-cloud model is a non-starter for many orgs; generic suggestions, no link to *your* code; enterprise pricing opaque |
| **yCrash** | Agent + SaaS | Commercial | 360° capture (GC log, thread dump, heap, netstat…), AI assistant over its own API outputs | Ops/APM product; heap analysis is one input; no code correlation |
| **YourKit** | Profiler (live + snapshots) | ~$449–$713 / seat / yr (official page snapshot) | Handles very large dumps, good UI, allocation profiling | Expert tool; per-seat cost; no AI; no repo correlation |
| **JProfiler** | Profiler | Commercial (per seat) | Deep live profiling, heap walker | Same as YourKit |
| **VisualVM / IntelliJ built-in** | Bundled | Free | Convenient | Shallow analysis; no dominators at MAT depth (VisualVM); no AI root cause |
| **Datadog / Dynatrace / APMs** | SaaS APM | $$$ | Continuous heap/allocation profiling, trend detection | Not dump-centric; Dynatrace docs point users to MAT for `.hprof` analysis; data leaves premises |
| **MCP servers**: *Heap Seance*, *mcp-mat* | OSS, tiny | Free | Let Claude/other agents drive MAT or JDK tools | Thin wrappers; depend on MAT CLI; low adoption; no UI |
| **Shark** (LeakCanary) | Kotlin library | Free (Apache-2.0) | Fast hprof parser + shortest-path + dominators, JVM & Android | Library only, no product |

### Key observations
1. **The engine is commoditised.** Two permissive OSS engines (MAT, HeapLens/Rust) and one library (Shark)
   already compute dominators and retained sizes well. Competing on "faster dominator tree" alone is a losing
   battle.
2. **Nobody closes the loop from heap → code path → verified root cause → fix.** MAT/YourKit stop at classes.
   HeapLens jumps to source *for a class* and lets an LLM chat about metadata. HeapHero gives generic advice.
   No tool says *"this OOM was caused by `ReportDownloader.fetchAll:16`, called from cron job X, with these values,
   and here is the patched code, verified against your repo."*.
3. **Non-developers are unserved.** SREs, support engineers and engineering managers get a dump at 3 a.m. and
   cannot read a dominator tree. Every existing tool assumes a JVM-memory expert.
4. **Privacy is the #1 objection to AI/cloud analysis.** Heap dumps contain secrets and PII. The winning product
   must be **local-first**, with explicit, auditable control over what goes to an LLM — or support fully local
   models.
5. **AI-agent workflows are emerging** (MCP servers for MAT, HeapLens `--mcp`), but they are thin. A *high-quality*
   MCP server exposing verified findings, code-linked paths and safe value access is open territory.

---

## 2. Where we win — the differentiators

| # | Differentiator | Why competitors can't easily copy it |
|---|---|---|
| D1 | **Heap ↔ code correlation as a first-class graph.** Every object node links to its class's declaration, the field that holds it, the allocation-shaped call sites, and live thread frames — rendered in an IDE-grade code viewer (Monaco) with heap annotations in the gutter ("2,491 live instances · 340 MB retained" on the line that declares the cache). | Requires owning both the heap index and a real code index (tree-sitter/JDT) in one product. IDE extensions borrow the IDE's index and can't ship a standalone experience. |
| D2 | **Verified root cause, not suggestions.** Rule-based detectors propose → AI agent investigates using *our* engine + code tools → every claim carries evidence and a verdict (`confirmed / by-design / needs-info`) with a confidence score. Crash-site stack (OOM `<init>` on a live thread) is treated as ground truth. | Needs the evidence model + detector corpus + benchmark set we are building. |
| D3 | **"Explain it like I'm on call" mode** — a plain-language incident story ("A nightly job downloaded a 900 MB file fully into memory…"), a timeline, a severity, owner hints from `git blame`, and a one-click ticket (Jira/GitHub/ADO markdown). | UX + product focus; incumbents target experts. |
| D4 | **Bring any repo** — local folder, Git (GitHub/GitLab/Bitbucket/Azure DevOps), SVN, zip, *plus* dependency source jars and decompilation for third-party libraries (many real crashes are in a library not in the repo). Pin the analysis to the **commit/tag deployed** when the dump was taken. | Most tools only know "the open workspace". |
| D5 | **Local-first, security-grade privacy.** Single signed EXE; dump never leaves the machine; PII/secret redaction *before* anything reaches an LLM; "send preview" showing the exact payload; BYO key, enterprise gateway, or fully local model (Ollama/LM Studio); audit log. | HeapHero/yCrash are cloud-first; HeapLens is consent-gated but not redaction-first. |
| D6 | **Fix proposals verified against code** — AI writes a patch (diff) for the culprit, the tool re-checks that the patch addresses the retention path, and exports a PR. Optional: generate a JMH/unit regression test that reproduces the growth. | Needs D1 + D2. |
| D7 | **Multi-dump intelligence** — compare N dumps over time, growth-rate per class/retainer, "this leak is the same one as INC-1234 from March" via a local fingerprint store. | Requires persistent fingerprints of findings. |
| D8 | **First-class MCP server** — so Claude Code / Cursor / Copilot agents can ask "why did prod OOM?" and get verified, code-linked findings, with redaction enforced server-side. | Thin MCP wrappers exist; a rich, safe one does not. |
| D9 | **Beyond heap dumps (v2)** — ingest GC logs, thread dumps, JFR, `-XX:NativeMemoryTracking` and container limits (`-Xmx` vs cgroup) to explain *non-heap* OOMs (Metaspace, direct buffers, "unable to create native thread", container OOMKilled). | Most dump tools are blind to these — and these are a large share of real incidents. |

### Positioning statement
> *For engineering and on-call teams who get a Java OutOfMemoryError in production, **[product]** is a local-first
> desktop analyser that turns a heap dump plus your source repo into a verified, code-linked root cause and a fix —
> readable by anyone, browsable like an IDE. Unlike MAT or YourKit, it explains the "why" in your own code; unlike
> cloud analysers, your dump never leaves your machine.*

---

## 3. Target users

| Persona | Need | What they'll use |
|---|---|---|
| **Backend developer** | Find and fix the leak in their code fast | IDE-style code view, retention paths, AI fix + PR |
| **SRE / on-call** | Understand the incident at 3 a.m., decide restart vs. rollback vs. page owner | Incident summary, severity, owner hint, ticket export |
| **Support / QA engineer (non-coder)** | Triage customer dumps, attach a clear report | Plain-language report, "whose data is this" (tenant/account), PDF/HTML export |
| **Engineering manager** | Trend and recurrence across services | Multi-dump history, recurring-leak fingerprints |
| **AI-agent users** | Let Claude Code / Cursor investigate | MCP server |
| **Security / compliance** | Ensure dumps with PII are handled safely | Redaction policies, audit log, offline mode |

---

## 4. Business model options (for PRD)

| Tier | Contents | Notes |
|---|---|---|
| **Community (free)** | Desktop EXE, full engine, detectors, IDE view, local LLM (Ollama) support, MCP server (local) | Adoption engine; competes with MAT on UX |
| **Pro (per user, ~$20–40/mo)** | Cloud LLM integration (BYO key or bundled credits), AI root-cause + fix + PR, Git/SVN connectors, multi-dump timeline, report branding | Main revenue |
| **Team / Enterprise** | Self-hosted server mode (shared workspace, SSO/SAML, RBAC), policy-managed redaction, audit log export, LLM gateway support, priority support, air-gapped licence | High ACV; security-reviewed |

Open-core with Apache-2.0 engine is consistent with upstream licensing and builds trust (customers can audit what
touches their dumps).

---

## Sources
- [Eclipse MAT site](https://eclipse.dev/mat) · [MAT 1.14 plan](https://projects.eclipse.org/node/26287/plan)
- [HeapLens GitHub (Apache-2.0)](https://github.com/sachinkg12/heaplens) · [VS Marketplace](https://marketplace.visualstudio.com/items?itemName=guptasachinn.heaplens) · [Open VSX](https://open-vsx.org/extension/guptasachinn/heaplens) · [DEV article](https://dev.to/sachinkg12/heaplens-analyze-java-heap-dumps-inside-vs-code-with-ai-o9l)
- [HeapHero](https://heaphero.io/) · [How is HeapHero different](https://blog.heaphero.io/how-is-heaphero-different/) · [Top 5 heap dump analyzers (HeapHero blog)](https://blog.heaphero.io/top-5-heap-dump-analyzers-for-fixing-outofmemoryerror/) · [Capterra listing](https://www.capterra.com/p/180381/Heaphero/) · [zoftwarehub pricing](https://zoftwarehub.com/products/ycrash-heaphero/pricing)
- [yCrash AI assistant](https://blog.ycrash.io/building-jvm-troubleshooting-ai-assistant-using-ycrash/)
- [YourKit purchase](https://www.yourkit.com/java/profiler/purchase/)
- [Datadog memory-leak guide](https://docs.datadoghq.com/profiler/guide/solve-memory-leaks) · [Dynatrace community thread](https://community.dynatrace.com/t5/Open-Q-A/What-is-the-procedure-for-analysing-a-heap-dump-in-Dynatrace/m-p/196002)
- [Heap Seance MCP](https://glama.ai/mcp/servers/SegfaultSorcerer/heap-seance) · [mcp-mat](https://ai.g2.com/marketplace/tools/mcp-mat)
- [LeakCanary / Shark](https://docsearch.algolia.com/mcp/docs/repo/square/leakcanary) · [Android: analyzing Java memory](https://developer.android.com/topic/performance/memory/guide/java-memory)
- [Blueprint First, Model Second (arXiv 2508.02721)](https://arxiv.org/pdf/2508.02721) — LLM as bounded tool in a deterministic OOM workflow
- [Claude Code CLI reference](https://docs.anthropic.com/en/docs/claude-code/cli-reference) · [claude-code#62608 (allowedTools is additive)](https://github.com/anthropics/claude-code/issues/62608)
