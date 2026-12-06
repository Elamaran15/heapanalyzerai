# CTO Decision — Architecture & Open-Source Stack (v2)

| Field | Value |
|---|---|
| Version | **2.0 — decided** (replaces v1 of this document in full) |
| Date | 2026-10-27 |
| Owner | CTO |
| Inputs | 01 CTO review · 02 market research · 04 PRD · **05 independent review** · 06 test strategy · **07 verified open-source list** · `testing/` execution results |
| Status | Engineering baseline. Changes from here go through an ADR (§11). |

**What changed from v1:** we build **our own engine** (no HeapLens fork); one firm open-source pick per job, all
licence-verified in doc 07; the app window talks to the core over **Tauri IPC**, not a local web server; **NSIS**
installer instead of WiX/MSI; **dagre** instead of elkjs; **bring your own AI** (any provider, local model, Claude
Code / Codex CLI subscription, or the user's own agent via MCP — §4A); AI claims are **schema-enforced**; a defined **MCP process
model**; realistic **performance targets** (per object count, RAM-bounded) and a **realistic timeline** (private beta
Jun–Jul 2027, GA Dec 2027–Jan 2028).

---

## 1. Core Project Principles (adopted)

| # | Principle | What it means day to day |
|---|---|---|
| P1 | **We own our core.** | HPROF parser, index, graph algorithms, detectors and evidence model are written by us from the public HPROF format and published papers. Provable via commit history, ADRs and IP assignments. |
| P2 | **Ideas are free; code has a licence; names are someone's brand.** | Re-implementing features (dominator tree, leak suspects, query language) is fine. Copying code needs a compatible licence + attribution + ADR. Never use competitor names or marks. |
| P3 | **Permissive-only in the shipped product.** | Allowed: MIT, Apache-2.0, BSD-2/3, ISC, Zlib, CC0, Unlicense, Unicode-3.0, MPL-2.0 (unmodified, file-level). Anything else = build fails (`cargo-deny` + JS licence check). |
| P4 | **Other analysers are test oracles, never runtime dependencies.** | MAT, HeapLens, Shark, hprof-slurp run only on the bench/CI to compare our numbers. |
| P5 | **Every shipped byte has provenance.** | Built from source in our CI; CycloneDX SBOM per release; `THIRD_PARTY_NOTICES` generated and shown in-app. |
| P6 | **No customer or production data in repos, corpus or marketing.** | Corpus = synthetic reproducer apps + partner-run metrics-only harness. |
| P7 | **Deterministic facts first; AI is advisory and labelled.** | AI never changes a number. It *assesses* with citations; it never "verifies". |
| P8 | **The dump never leaves the machine by default.** | Every egress (cloud AI, MCP, export) is minimised, previewed, logged and policy-controlled. |
| P9 | **Our name is ours.** | Trademark clearance before any public artefact; no "lens", "HeapLens", "HeapQL". Codename until then: **OOM Analyzer**, CLI `oomx` (placeholder). |

---

## 2. The open-source stack — CTO decisions

One pick per job. Licences verified 2026-10-27 (doc 07). ✅ = permissive, ships freely with notice. ⚠️ = condition noted.

### 2.1 Core engine (our code, built on these crates)

| Job | **Decision** | Licence | Rejected alternatives (why) |
|---|---|---|---|
| Language | **Rust (stable)** | MIT/Apache | Python (prototype: GIL, 16 s per inbound lookup on 1 GB), Kotlin/JVM (needs bundled JRE) |
| Read dump without loading it | **memmap2** | MIT/Apache ✅ | — |
| Parallelism | **rayon** | MIT/Apache ✅ | — |
| HPROF parser | **Our own** (`heap-core::hprof`) | ours | HeapLens `jvm-hprof` (COIL-0.5, non-standard), MAT parser (EPL-2.0) |
| Dominators / retained size | **Our own**: iterative Cooper–Harvey–Kennedy on compact CSR arrays (Lengauer–Tarjan if benchmarks demand) | ours | petgraph (too memory-heavy for 100 M+ nodes; kept only for tests) |
| Index compression | **lz4_flex** (hot pages), **zstd** (cold/archived workspaces) | MIT / BSD-3 ✅ | — |
| Compressed dumps | **flate2** (`.gz`), **zip** (`.zip`) | MIT/Apache, MIT ✅ | — |
| Metadata, findings, history, audit | **rusqlite** (bundled SQLite) | MIT + public domain ✅ | Postgres/embedded KV (unneeded) |
| Fingerprints | **sha2** | MIT/Apache ✅ | — |
| Serialisation | **serde / serde_json** | MIT/Apache ✅ | pickle-style formats (prototype S5 RCE) |
| Errors / logs / CLI | **thiserror, anyhow, tracing, clap** | MIT/Apache ✅ | — |
| RAM detection (choose mode) | **sysinfo** | MIT ✅ | — |

### 2.2 Code intelligence & repositories

| Job | **Decision** | Licence | Notes / rejected |
|---|---|---|---|
| Parse source | **tree-sitter** + **tree-sitter-java** (MVP), **tree-sitter-kotlin-ng** (GA), tree-sitter-scala (v1.1) | MIT ✅ | Regex (prototype). Groovy grammar deferred (low adoption). |
| Semantic resolution (extends, imports, fields on superclasses, anonymous `$1` numbering) | **Our own resolver** on top of tree-sitter, with confidence labels | ours | JDT LS / Spoon / JavaParser-symbol-solver (licence mixes EPL/LGPL; heavy) — re-evaluate for v2 |
| Walk repo | **ignore** | Unlicense/MIT ✅ | — |
| Git | **gix (gitoxide)** — clone/checkout/blame, HTTPS token at MVP, SSH at GA | MIT/Apache ✅ | git2/libgit2 (GPL-2.0 + linking exception). **Fallback** if a Phase-0 spike fails on Windows: user's system `git` with hardened flags (`core.hooksPath=NUL`, no submodules, `protocol.file.allow=never`). |
| SVN (GA) | **User's installed `svn` CLI** (Apache Subversion), detected at runtime | Apache-2.0 ✅ | Not bundled at MVP. |
| Zip repos | **zip** | MIT ✅ | Zip-bomb limits (size, ratio, entries) enforced. |
| Library sources | **Maven/Gradle source jars** from local caches (`~/.m2`, Gradle cache); **quick-xml** for `pom.xml` | MIT ✅ | — |
| Decompiler (GA, **free tier**) | **Vineflower**, run on the **user's installed Java 11+**; optional download otherwise | Apache-2.0 ✅ (+ ⚠️ we do **not** bundle a JRE) | CFR (MIT) as fallback; bundling OpenJDK avoided (GPL-2.0+CE obligations). |
| Credentials | **keyring** (Windows Credential Manager / macOS Keychain) | MIT/Apache ✅ | Config files (never). |
| Diffs for fixes (GA) | **similar** | Apache-2.0 ✅ | — |

### 2.3 Desktop app, packaging, AI, MCP

| Job | **Decision** | Licence | Notes / rejected |
|---|---|---|---|
| Desktop shell | **Tauri 2** | Apache/MIT ✅ | Electron (size, Node surface), PyInstaller |
| UI ↔ core | **Tauri IPC commands + events** | — | Loopback HTTP server for the window (review 03-2: needless attack surface) |
| Optional "open in browser" (GA, off by default) | **axum + tower-http**, loopback only, token in header, Host/Origin allow-list | MIT ✅ | — |
| Windows installer | **NSIS** via Tauri bundler → signed `setup.exe` (per-user, no admin) | zlib ✅ | **WiX/MSI rejected** — v6+/v7 binaries require the paid Open Source Maintenance Fee for companies >$10k revenue. Revisit only if enterprise customers demand MSI. |
| Auto-update | **tauri-plugin-updater** (signature-verified) | Apache/MIT ✅ | Update key in offline/HSM custody, rotation plan. |
| Code signing | Decide in Phase 0: **Azure Trusted Signing** vs OV certificate (cost + SmartScreen reputation); sign from first beta | n/a | "EV = instant SmartScreen trust" no longer assumed. |
| HTTP to AI providers | **reqwest + rustls** | MIT/Apache ✅ | — |
| AI providers | **Bring your own AI** (§4A): our own thin adapters for 3 wire protocols — **Anthropic Messages**, **OpenAI-compatible** (OpenAI, Azure OpenAI, OpenRouter, Mistral, Groq, DeepSeek, Ollama, LM Studio, vLLM, LiteLLM/enterprise gateways), **Google Gemini** — plus **agent-CLI adapters** (Claude Code, Codex CLI, Gemini CLI) and **MCP** for any agent. Model IDs always in config. | API terms of each provider | Multi-provider crates `genai` (MIT/Apache, v0.7 pre-1.0), `rig-core` (MIT), `async-openai` (MIT) evaluated — rejected for the core path (pre-1.0 churn, we need exact control of tool calls/structured output); `async-openai` allowed if the OpenAI adapter grows complex. |
| Schema for AI output | **schemars** (generate JSON Schema from our Rust types) + **jsonschema** (validate every response) | MIT ✅ | — |
| Local AI | **Any OpenAI-compatible local server** — Ollama, LM Studio, llama.cpp server, vLLM (user-installed). Recommended model **Qwen3-Coder** | MIT / Apache-2.0 ✅ | Not bundled. Models with non-OSI licences (some Llama) user-selectable, never default. |
| MCP server | **rmcp** (official MCP Rust SDK), stdio | Apache-2.0 ✅ | — |
| MCP ↔ running app | **tokio named pipes** (Windows) / Unix socket (later) — built into tokio | MIT ✅ | — |
| Redaction rules | **Our own Rust engine**, patterns informed by gitleaks / detect-secrets (attributed) | MIT / Apache-2.0 ✅ | Presidio (Python runtime). |
| Encryption at rest | **age** (workspace files) | MIT/Apache ✅ | Optional at beta, default on at GA. |
| Crash reporting | **None at MVP.** GA: opt-in **sentry-rust**, stack-only, no memory, scrubbed | MIT ✅ | Minidumps (would contain dump PII). |

### 2.4 Frontend (IDE-like UI)

| Job | **Decision** | Licence | Rejected |
|---|---|---|---|
| Framework | **React 19 + TypeScript + Vite** | MIT / Apache ✅ | Vanilla single HTML (prototype) |
| Code view (the "IDE") | **monaco-editor** + **@monaco-editor/react** (read-only, file tree, tabs, go-to-definition, gutter heap badges, inline values, peek retention path) | MIT ✅ | CodeMirror (fewer IDE affordances) |
| Syntax highlight in reports | **shiki** | MIT ✅ | — |
| Big tables | **@tanstack/react-table + react-virtual** | MIT ✅ | — |
| Data fetching / state | **@tanstack/react-query** (over Tauri IPC), **zustand** | MIT ✅ | Redux (overkill) |
| Retention graph | **@xyflow/react** + **@dagrejs/dagre** layout | MIT ✅ | **elkjs (EPL-2.0/GPL-3.0) rejected** |
| Charts (treemap, sunburst, timeline) | **echarts** + echarts-for-react | Apache-2.0 (reproduce NOTICE) / MIT ✅ | — |
| Styling / components | **Tailwind 4 (compiled, no CDN)** + **Radix UI** (shadcn pattern) + **lucide-react** icons | MIT / ISC ✅ | Runtime CDN (prototype S10) |
| AI answers | **react-markdown** with raw HTML **disabled**, remote images/links blocked; **DOMPurify** (Apache-2.0 option) for exported reports | MIT / Apache ✅ | Rendering AI HTML (prototype S7) |
| Fix diffs (GA) | **diff2html** | MIT ✅ | — |
| i18n readiness | **i18next** | MIT ✅ | — |

### 2.5 Quality, security & compliance (dev/test only — not shipped)

| Job | **Decision** |
|---|---|
| Rust tests | cargo test, **proptest**, **insta** snapshots, **criterion** benchmarks |
| Parser fuzzing | **cargo-fuzz** (seed corpus = the 11 malformed inputs already built in `testing/`) |
| UI tests | **vitest**, **Playwright**, **axe-core** (WCAG 2.2 AA core flows) |
| Correctness oracles | **Eclipse MAT**, **HeapLens**, **Shark**, **hprof-slurp**, JDK **jcmd/jmap** — run externally on the bench only |
| Licence gate | **cargo-deny** (P3 allow-list) + JS licence check; **cargo-about** → `THIRD_PARTY_NOTICES` |
| Supply chain | **cargo-audit**, **CycloneDX** SBOM, **Trivy** on artefacts, **gitleaks** pre-commit (also blocks `*.hprof`) |

### 2.6 Explicitly rejected (summary)
HeapLens engine/`jvm-hprof` (P1, COIL-0.5) · Eclipse MAT embedded (EPL-2.0, JVM) · Shark at runtime (JVM) · elkjs
(EPL/GPL) · WiX v6+/v7 binaries (OSMF EULA) · libgit2 (GPL+exception; gix instead) · bundled JRE (GPL+CE duties) ·
any GPL/AGPL/LGPL/SSPL/BUSL in shipped code · runtime CDNs · Python runtime in the product.

---

## 3. Architecture

### 3.1 Process model

```
┌──────────────────────────── oomx.exe (one signed binary, two modes) ────────────────────────────┐
│                                                                                                   │
│  MODE A — Desktop app (Tauri)                                                                     │
│  ┌──────────────────────────┐   Tauri IPC (commands + events, no network port)                    │
│  │ WebView: React + Monaco  │◄─────────────────────────────────────────────┐                      │
│  └──────────────────────────┘                                              │                      │
│                                  ┌─────────────────────────────────────────┴─────────────────┐    │
│                                  │ app-core (Rust)                                            │    │
│                                  │  jobs scheduler · workspace manager · policy · audit log  │    │
│                                  │  ├─ heap-core      parse/index/dominators/paths/values    │    │
│                                  │  ├─ code-intel     tree-sitter + resolver + sources       │    │
│                                  │  ├─ detectors      rules → Findings + Evidence            │    │
│                                  │  ├─ ai-core        provider trait, agent loop, typed tools│    │
│                                  │  ├─ privacy-guard  redaction, egress preview, policy      │    │
│                                  │  └─ connectors     folder · zip · Git (gix) · SVN (cli)   │    │
│                                  └───────────────▲───────────────────────────────────────────┘    │
│                                                  │ named pipe (per-user ACL, session handshake)   │
│  MODE B — `oomx mcp` (spawned by Claude Code / Cursor over stdio)                                 │
│  ┌───────────────────────────────┐               │                                                │
│  │ rmcp server → thin proxy ─────┼───────────────┘   if app not running: read-only summaries      │
│  └───────────────────────────────┘                    from the workspace store (no raw values)    │
│                                                                                                   │
│  MODE C — `oomx analyze` (headless CLI, Windows at MVP; Linux at GA) → workspace + HTML report     │
└───────────────────────────────────────────────────────────────────────────────────────────────────┘
        │ only redacted, previewed, user-approved payloads
        ▼
  Whatever AI the user has (§4A):
   • API key   → Anthropic · OpenAI · Gemini · Azure OpenAI · OpenRouter · enterprise gateway (OpenAI-compatible)
   • Local     → Ollama · LM Studio · llama.cpp · vLLM (OpenAI-compatible on localhost)
   • Subscription via installed CLI → Claude Code · Codex CLI · Gemini CLI (run headless, locked down)
   • Their own agent drives us     → Claude Code · Codex · Cursor · Copilot · Gemini CLI … via MCP (mode B)
```

### 3.2 Analysis pipeline

| Step | What happens | Owner crate |
|---|---|---|
| 1. Ingest | Validate header (HPROF 1.0.1/1.0.2/1.0.3, 4/8-byte IDs); detect `.gz`/`.zip` (decompress to workspace, disk-space check first); **detect and explain unsupported** inputs: OpenJ9 PHD, Android HPROF (GA via conversion), truncated dumps (OOMKilled mid-write → partial analysis with warning), >4 GB segments handled. SHA-256 → workspace id. | heap-core |
| 2. Index | One sequential pass (parallel decode by segment): class table, field layouts, strings, roots, thread stacks + frame locals, object table, **outbound and inbound** edge arrays (CSR), with field ids on edges. | heap-core |
| 3. Graph | Dominators, retained sizes, class-level aggregates; GC-root shortest paths lazily (excluding weak/soft refs by default). | heap-core |
| 4. Size model | Shallow sizes computed from a documented model (compressed oops/class pointers, 8-byte alignment, JDK 24+ compact headers), auto-detected, user-overridable; parity tolerance vs MAT ±2 %. | heap-core |
| 5. Code index | tree-sitter over the chosen commit; resolver for `extends`/imports/inner classes; source jars; (GA) decompiler. Every anchor has `confidence` and `source: repo|sourcejar|decompiled`. | code-intel |
| 6. Correlate | Classes, fields, frames, allocation-shaped call sites → code anchors. | code-intel |
| 7. Detect | Rules emit `Finding` + structured `Evidence` + fingerprint. | detectors |
| 8. AI assess (opt-in) | Typed tools over redacted evidence; schema-enforced claims; verdicts are labelled assessments. | ai-core + privacy-guard |
| 9. Present / export | IPC to UI; HTML/Markdown export (GA: PDF/SARIF); MCP. | app-core |

### 3.3 Workspace (on disk, per analysis)

```
%LOCALAPPDATA%\OOMAnalyzer\workspaces\<sha256>\
  manifest.json          engine_version, detector_version, size_model, dump path/hash, repo refs (no secrets)
  objects.bin  edges_out.bin  edges_in.bin  dom.bin  retained.bin  classes.bin  strings.bin   (mmap, lz4 pages)
  meta.sqlite            findings, evidence, anchors, audit log, chat history
```
Never next to the dump (fixes prototype S11). ACL = current user. Encrypted with **age** (optional beta → default GA).
Auto-purge after N days (setting). "Secure delete analysis" action.

### 3.4 Engine memory budget & limits
- Target **≤ 40 bytes per object** resident in in-memory mode (objects + CSR edges + dominator arrays).
- Hard ceiling: never exceed **70 % of physical RAM**. MVP: if the estimate (from a header pre-scan) exceeds it,
  refuse with exact guidance ("run `oomx analyze` on a machine with ≥ X GB"). GA: switch to disk-backed edge
  storage automatically.

### 3.5 Data model (core)

```text
Analysis   { id, dump_sha256, jvm_info, heap_stats, timings, repo_refs[], engine_version, detector_version, size_model }
Finding    { id, fingerprint, detector, severity, title, plain_summary, mechanism, retained_bytes, retained_pct,
             evidence[], code_anchors[], fixes[], assessment?, status (open|ack|fixed|false_positive) }
Evidence   { id, kind (count|size|value_dist|path|frame|histogram|config), data, redaction_level }
CodeAnchor { repo, commit, file, line, symbol, role (declaration|field|allocation|frame|static), confidence, source }
Assessment { verdict: likely-real|likely-by-design|needs-more-info, confidence, claims[] }   // AI, labelled
Claim      { text, kind: observed|inferred, citations[] (min 1: evidence id or code anchor) }
```
Retained size across related classes: **max, never sum** (prototype lesson).

### 3.6 Detectors (MVP = 8, written from a generic founder-written spec)
crash-site (OOM `<init>` on a live stack) · full-buffering of large data (`byte[]` via `ByteArrayOutputStream`, fully
read result sets) · per-key duplication · static holder / unbounded collection · captured outer (`this$0`) ·
client/factory churn (metadata objects rebuilt per call) · ThreadLocal leak · engine waste (duplicate strings, empty
collections). GA adds: classloader leak, listener leak, finaliser backlog, multi-dump growth.

---

## 4. AI design (safe by construction)

1. **Deterministic first** — the AI only runs on findings and evidence the engine already produced (P7).
2. **Typed tools only**, executed by us with redaction applied: `get_finding`, `get_evidence`, `get_retention_path`,
   `get_instances(limit)`, `get_value_distribution`, `get_thread_stack`, `read_code(file, range)`, `search_code`,
   `find_references`, `git_blame` (GA), `propose_patch` (GA). No shell, no filesystem, no network.
3. **Schema-enforced claims** — the model must return `claims[]` each with ≥ 1 citation; we validate citations
   mechanically (ids exist, file:line exists at that commit) and render the narrative only from valid claims.
4. **Injection hygiene** — heap strings are length-capped, control-chars stripped, wrapped in typed `heap_value`
   fields; verdict changes may only cite *code* or *engine evidence*, never heap text; an injection corpus (incl.
   verdict-manipulation strings) runs in CI.
5. **No exfiltration through rendering** — markdown without raw HTML; remote images/links stripped; CSP
   `default-src 'self'`.
6. **Egress preview** — the user sees the exact redacted payload and token/cost estimate before the first cloud call
   per analysis; every call logged in the audit log.
7. **Modes:** Off (default) · Cloud redacted · Cloud with values (explicit per-analysis opt-in) · Local model.
   These apply to *every* provider in §4A.
8. **Costs** — computed from a price table in config per provider/model; per-analysis budget cap. For subscription
   CLIs we show "uses your Claude/ChatGPT plan quota" instead of a $ figure.

## 4A. Bring your own AI — users use whatever AI they already have

**Decision:** the product never requires *our* AI account. The user picks any AI they already pay for or run
locally. All paths go through the same `ai-core` pipeline (typed tools, redaction, egress preview, audit,
schema-enforced claims), so the safety rules in §4 hold no matter which AI is chosen.

### 4A.1 Four ways to connect

| Path | Who it suits | How it works | Login / cost | MVP? |
|---|---|---|---|---|
| **1. API key** | Teams with an API account or company gateway | Our adapters speak 3 protocols: **Anthropic Messages**, **OpenAI-compatible** (OpenAI, Azure OpenAI, OpenRouter, Mistral, Groq, DeepSeek, LiteLLM / any corporate gateway — just a base URL + key), **Gemini**. Full tool calling + structured output → full agent. | Key in OS keychain; pay-per-use on their account | Anthropic, OpenAI, OpenAI-compatible: **MVP**. Gemini, Azure-specific auth, Bedrock/Vertex (or via gateway): **GA** |
| **2. Local model** | Air-gapped / privacy-strict users | Same OpenAI-compatible adapter pointed at `localhost` (Ollama, LM Studio, llama.cpp server, vLLM). Nothing leaves the machine. | Free; needs a capable GPU/CPU | **MVP** (it is the same adapter) |
| **3. Installed agent CLI (their subscription)** | Developers with a Claude Pro/Max or ChatGPT plan but no API key | We run their CLI headless, locked down, with **our MCP server as its only tool source** and a JSON schema for the answer: **Claude Code** `claude -p --bare --tools "" --strict-mcp-config --mcp-config <ours> --json-schema <schema> --max-turns N --output-format json` · **Codex CLI** `codex exec --sandbox read-only --output-schema <file> --json` (MCP + config isolation via a generated config; spike needed) · **Gemini CLI** headless `--output-format json` (tool/MCP restriction flags to be verified in a spike). Detected automatically if installed and logged in. | Uses their plan quota; no key stored by us | Claude Code + Codex CLI: **MVP**, Gemini CLI: **GA** (after spike) |
| **4. Their agent drives us (MCP)** | People who live in Claude Code, Codex, Cursor, Copilot, Gemini CLI, Windsurf… | They add `oomx mcp` to their agent; their agent calls our read-only tools (§5). No AI settings in our app at all. | Their tool, their plan | **MVP** |

### 4A.2 Safety rules that differ by path
- **Paths 1–2:** we hold the whole conversation, so all §4 controls apply directly.
- **Path 3 (agent CLIs):** these tools have shell/file tools of their own. We (a) disable built-in tools (`--tools ""`
  for Claude Code; `--sandbox read-only` for Codex, which still allows *reading* files — so we run it in an empty
  scratch working directory and pass only redacted evidence), (b) expose only our MCP tools, (c) ignore the user's
  own MCP servers/hooks/plugins (`--bare`, `--strict-mcp-config`; Codex config isolation), (d) cap turns and time,
  (e) validate the final JSON against our schema. The UI labels this mode "runs your own CLI on this computer".
  Never use `bypassPermissions`/`danger-full-access` (prototype S1).
- **Path 4 (MCP):** their agent may have shell/write access, so the §5 MCP rules apply (session approval, no raw
  heap strings by default, warning on the setup screen).
- **Enterprise policy file (GA):** allow-list of permitted paths/providers/endpoints (e.g. "only our Azure OpenAI
  gateway" or "local models only").

### 4A.3 Capability tiers (models are not equal)
| Tier | Requirement | Features enabled |
|---|---|---|
| **Full agent** | tool calling + JSON-schema output, ≥ 64k context | Investigation with typed tools, assessments, incident story, chat, (GA) fix diffs |
| **Single-shot** | JSON output only | We pre-build the evidence pack; model returns schema JSON once; we validate and retry up to 2× |
| **Chat only** | plain text | Explain-this-finding chat; no assessments shown on findings |

On first use we run a 30-second **capability probe**. Each provider/model also gets a **quality badge** from our
held-out corpus runs: *Tested* (we publish its accuracy), *Compatible* (passes the probe), *Untested*. Users can
choose anything; the badge just tells them what to expect.

### 4A.4 `ai-core` design
```
trait AiBackend {                       // one implementation per path
    fn capabilities(&self) -> Caps;     // tools, schema, context, streaming
    async fn run(&self, task: AiTask, tools: &ToolSet, budget: Budget) -> Result<ValidatedAnswer>;
}
AnthropicApi · OpenAiCompatible · GeminiApi · ClaudeCodeCli · CodexCli · GeminiCli
```
`AiTask` carries the redacted evidence and our JSON schema; `ToolSet` is the same typed tool list everywhere (served
in-process for paths 1–2, via our MCP server for path 3). Every backend's output passes the same claim validator.
Adding a new provider = one adapter + a probe + a corpus run; no change to the rest of the product.

## 5. MCP design
- `oomx mcp` (stdio, spawned by the client) is a **thin proxy** to the running app over a per-user named pipe.
- On first connection the running app shows an approval prompt bound to that session (client names are
  self-declared and spoofable, so approval is per session, not per name).
- **Default scope = summaries + findings + code anchors, no raw heap strings** (hashes/categories only); values only
  if the user raises the scope for that session. Same redaction + audit as the UI.
- If the app is not running: read-only summaries from existing workspaces.
- Setup screen warns that MCP output goes into an agent that may have shell/write access.
- MVP tools (read-only): `list_analyses`, `get_incident_summary`, `list_findings`, `get_finding`,
  `get_retention_path`, `get_thread_stack`, `read_code`, `search_code`. GA adds `compare_dumps`, `get_value_distribution`.

## 6. Security model (summary)

| Threat | Control |
|---|---|
| Other local apps / websites reaching the core | No network port by default (IPC). Browser mode (GA) = loopback + header token + Host/Origin allow-list. |
| Secrets/PII in dumps | Redaction before any egress; mask only detected secrets/PII in UI (decoded values otherwise visible — the product's value); policy file (GA). |
| XSS from heap/AI content | React escaping only; no raw HTML; DOMPurify for exports; CSP. |
| Malicious dump / zip / repo | Fuzzed Rust parser; decompression limits; repos parsed, never built or executed; no Git hooks. |
| Credentials | OS keychain only; never logged. |
| Data at rest | User-profile workspaces, ACLs, age encryption. Threat model stated: protects lost disks/backups/other OS users, not same-user malware. |
| Update hijack | Signed updates; key in offline/HSM custody with rotation plan. |
| Crash reports | None at MVP; GA opt-in, stack-only, scrubbed. |
| Clipboard | Exports note that Windows cloud clipboard may sync copied text. |
| Supply chain | P3–P5 gates, SBOM, pinned lockfiles, no runtime CDN. |

Every prototype finding S1–S12 (+ S13 unconsented PII egress) has a regression test in `docs/06-TEST-STRATEGY.md`.

## 7. Performance targets (replace v1 §6)

Reference machine: 8 cores, 32 GB RAM, NVMe. Measured on the synthetic corpus, oracles = MAT/jcmd.

| Metric | Target |
|---|---|
| Parse + index + dominators | ≤ 2.5 s per million objects (1 GB ≈ 15–25 M objects → ≤ 60 s; 5 GB → ≤ 5 min) |
| Peak memory | ≤ 40 B/object; never > 70 % of physical RAM |
| MVP supported size | dumps whose object graph fits the budget (≈ 10 GB on 32 GB; ≈ 3–4 GB on 8 GB laptops) |
| 20 GB dumps | GA, on ≥ 64 GB machines or via the headless CLI; disk-backed mode |
| UI interactions after indexing | < 200 ms p95 (paths with field names, values, instances, code jumps) |
| Re-open analysed dump | < 3 s |
| Correctness | histogram exact vs `jcmd GC.class_histogram`; retained sizes within ±2 % of MAT on ≥ 90 % of corpus dumps |

Baseline from our prototype test run (8 GB laptop): inbound/field-name lookup **16 s** on a 1 GB / 10 M-object dump
— the new engine must make this < 200 ms via stored inbound edges.

## 8. Repository layout

```
oom-analyzer/
  crates/
    heap-core/       # our HPROF parser, index, size model, dominators, paths, values
    code-intel/      # tree-sitter indexing, resolver, source jars, decompiler bridge
    detectors/       # rules, evidence, fingerprints
    ai-core/         # AiBackend trait; Anthropic / OpenAI-compatible / Gemini / Claude Code / Codex / Gemini CLI adapters; probe; claim validation
    privacy-guard/   # redaction rules, egress preview, policy, audit
    connectors/      # folder, zip, gix, svn-cli
    app-core/        # jobs, workspaces, IPC command handlers
    mcp/             # rmcp server + named-pipe proxy
    cli/             # oomx analyze | mcp | purge
  apps/
    desktop/         # Tauri shell (NSIS bundler config, updater)
    web/             # React + Monaco UI
  bench/
    reproducers/     # synthetic leak apps (from testing/fixtures/java)
    oracles/         # scripts running MAT / HeapLens / Shark / jcmd externally
    harness/         # accuracy + performance runner (dev set vs held-out set)
  docs/  adr/
  THIRD_PARTY_NOTICES.txt   # generated by cargo-about + JS notice tool
  deny.toml                 # cargo-deny licence allow-list (P3)
```

## 9. Delivery plan (realistic)

Team: 3 engineers (Rust engine · Rust platform/code-intel/AI · frontend) + founder (product, design partners, legal).

| Phase | Timing (from Nov 2026 start) | Exit criteria |
|---|---|---|
| **0. Foundations** | Nov–Dec 2026 (4–6 wks) | Name shortlist cleared; repo/CI with licence gate, SBOM, signing decision; synthetic corpus v1 (≥ 10 reproducers, dev/held-out split); oracle harness; spikes: gix on Windows, tree-sitter resolver, Tauri IPC throughput, NSIS + updater. |
| **1. Engine** | Jan–Mar 2027 (~12–14 wks) | Own parser/index/dominators/paths/values/threads; correctness + performance targets (§7) on corpus; CLI `oomx analyze`. **Contingency gate (≈ week 14):** if parity missed, beta may run HeapLens *built from source by us, unmodified, as a separate sidecar* behind the `HeapEngine` trait, with full licence compliance, telemetry off, and a written cut-over before GA. |
| **2. Code + detectors** | Mar–May 2027 | Folder/zip/Git HTTPS; resolver; 8 detectors; anchor precision ≥ 90 % for class/field declarations. |
| **3. UI** | Feb–Jun 2027 (parallel) | Overview/story, Findings, Detail, Monaco code view, Retention graph, Threads, Values; Plain/Expert; WCAG AA core flows. |
| **4. AI + MCP** | Apr–Jun 2027 | Bring-your-own-AI: Anthropic API, OpenAI API, any OpenAI-compatible endpoint (incl. local Ollama/LM Studio), Claude Code CLI and Codex CLI adapters; capability probe; schema-enforced claims, egress preview, audit; MCP read-only summaries. |
| **Private beta** | **≈ Jun–Jul 2027** | Windows signed NSIS installer + updater; held-out corpus results published internally; zero open Critical/High security defects. |
| **GA** | **≈ Dec 2027 – Jan 2028** | Disk-backed mode, SSH Git, version picker, source jars, decompiler, SVN, Gemini API + Gemini CLI, Azure/Bedrock/Vertex auth, provider policy file, compare 2 dumps, PDF/SARIF, Linux headless CLI, licensing, encryption default, external pen test, macOS if ≥ 3 design partners need it. |
| v1.1+ | 2028 | Fix diffs + PR, patch check, multi-dump timeline, Kotlin/Scala, GC log/thread dump/JFR inputs, team features. |

## 10. Decisions that need the founder (blocking Phase 0)
1. **Product name** (P9) and trademark search.
2. **Signing route**: Azure Trusted Signing vs OV certificate (budget).
3. **Hiring**: one strong Rust engine engineer is the critical path.

## 11. Architecture Decision Records to create in `docs/adr/`
ADR-001 Own engine, others as oracles · ADR-002 Licence policy (P3) · ADR-003 Tauri IPC, no default port ·
ADR-004 NSIS over WiX · ADR-005 gix with system-git fallback · ADR-006 dagre over elkjs · ADR-007 Decompiler via
user's Java · ADR-008 Schema-enforced AI claims · ADR-009 MCP proxy + session approval · ADR-010 Size model &
MAT tolerance · ADR-011 Workspace location & encryption · ADR-012 Model IDs in config · ADR-013 Bring your own AI
(4 connection paths, own adapters, capability tiers) · ADR-014 Locked-down agent-CLI invocation (Claude Code, Codex,
Gemini CLI).
