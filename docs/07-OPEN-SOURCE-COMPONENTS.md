# Open-Source Components — verified licence list

**Verified on:** 2026-10-27, directly from the official registries (crates.io API, npm registry, GitHub API / licence
files, project licence pages). Version shown = latest stable at verification time.
**Purpose:** which open-source projects we can safely use in a **closed-source, commercial** product, which need
care, and which we must avoid.
**Principle (from doc 05):** we *own* our core engine. Open source is used for **infrastructure** (UI, parsing
source code, storage, networking, packaging) — never to copy a competitor's core. Heap-analysis tools from other
projects are **test oracles only** (we compare our results with theirs; we never ship their code).

> Not legal advice. Licences change between versions — the CI licence gate (§6) re-checks every build. Confirm with
> an IP lawyer before commercial launch.

---

## Legend

| Mark | Meaning |
|---|---|
| ✅ **Use** | Permissive licence (MIT, Apache-2.0, BSD, ISC, zlib, CC0, Unlicense, public domain). Ship freely; keep the copyright/licence notice in our `THIRD_PARTY_NOTICES`. |
| ⚠️ **Use with conditions** | Allowed, but has a specific obligation or catch — read the note. |
| 🧪 **Dev/test only** | Fine as a build or test tool; **must not be shipped inside the product**. |
| ❌ **Avoid** | Licence or commercial terms conflict with a closed-source paid product, or strategic risk. |

---

## 1. Core engine (Rust) — building blocks for *our own* HPROF engine

| Component | Use for | Licence (verified) | Version | Mark |
|---|---|---|---|---|
| memmap2 | Memory-map multi-GB dump files | MIT OR Apache-2.0 | 0.9.12 | ✅ |
| rayon | Parallel indexing / dominator computation | MIT OR Apache-2.0 | 1.12.0 | ✅ |
| petgraph | Graph utilities (reference, small graphs) | MIT OR Apache-2.0 | 0.8.3 | ✅ |
| dashmap | Concurrent maps | MIT | 6.2.1 | ✅ |
| bytes | Zero-copy byte buffers | MIT | 1.12.1 | ✅ |
| flate2 | Read `.hprof.gz` | MIT OR Apache-2.0 | 1.1.10 | ✅ |
| zip | Read zipped dumps / zipped repos | MIT | 9.1.2 | ✅ |
| zstd | Compress our on-disk index | BSD-3-Clause | 0.14.3 | ✅ |
| lz4_flex | Fast index compression (pure Rust) | MIT | 0.14.0 | ✅ |
| sha2 | Dump fingerprint (SHA-256) | MIT OR Apache-2.0 | 0.11.1 | ✅ |
| rusqlite + libsqlite3-sys | Findings, history, audit log | MIT (+ SQLite: **public domain**) | 0.41.0 | ✅ |
| serde / serde_json | Serialisation | MIT OR Apache-2.0 | 1.0.229 / 1.0.154 | ✅ |
| thiserror / anyhow | Errors | MIT OR Apache-2.0 | 2.0.21 / 1.0.104 | ✅ |
| tracing | Logging | MIT | 0.1.44 | ✅ |
| clap | CLI (`analyze`, `mcp`, `purge`) | MIT OR Apache-2.0 | 4.6.7 | ✅ |
| sysinfo | Detect RAM → choose in-memory vs disk-backed mode | MIT | 0.39.6 | ✅ |
| tempfile, directories, uuid, chrono, once_cell, regex | Utilities | MIT/Apache-2.0 dual (all) | — | ✅ |

**Not used:** the HeapLens engine and its vendored `jvm-hprof` parser (COIL-0.5, non-standard) — see §5.
Algorithms we implement ourselves from public sources: HPROF format (JDK docs), Lengauer–Tarjan / Cooper–Harvey–
Kennedy dominators, BFS shortest GC-root paths.

## 2. Source-code intelligence & repo connectors

| Component | Use for | Licence (verified) | Version | Mark |
|---|---|---|---|---|
| tree-sitter (core) | Parse source code | MIT | 0.27.1 | ✅ |
| tree-sitter-java | Java grammar | MIT | 0.23.5 | ✅ |
| tree-sitter-kotlin-ng | Kotlin grammar | MIT | 1.1.0 | ✅ |
| tree-sitter-scala | Scala grammar | MIT | 0.26.3 | ✅ |
| tree-sitter-groovy | Groovy grammar | MIT | 0.1.2 | ⚠️ low adoption (last release 2024-11) — evaluate quality before relying on it |
| ignore | Fast repo walking honouring `.gitignore` | Unlicense OR MIT | 0.4.33 | ✅ |
| notify | Watch local repo for changes | CC0-1.0 | 8.2.1 | ✅ |
| **gix (gitoxide)** | Git clone / checkout / blame in pure Rust | MIT OR Apache-2.0 | 0.90.0 | ✅ **preferred Git library** |
| git2 (+ libgit2) | Alternative Git library | crate MIT/Apache; **libgit2 = GPL-2.0 with linking exception** (verified COPYING) | 0.21.0 | ⚠️ linking unmodified is allowed; modifying libgit2 brings GPL duties. Prefer gix. |
| Apache Subversion (`svn` CLI) | SVN checkout/export | Apache-2.0 | — | ✅ ship or require installed `svn`; include NOTICE |
| keyring | Store Git/SVN/LLM credentials in OS keychain | MIT OR Apache-2.0 | 4.2.0 | ✅ |
| quick-xml | Read `pom.xml` to find source jars | MIT | 0.42.0 | ✅ |
| **Vineflower** | Decompile library classes with no source | Apache-2.0 | — | ⚠️ needs a Java runtime (see JDK row) |
| CFR | Alternative decompiler | MIT | — | ⚠️ needs a Java runtime; last push 2026-06 |
| OpenJDK runtime (Eclipse **Temurin** build) | Run the decompiler | GPL-2.0 **with Classpath Exception** (repo licence verified GPL-2.0; CE is part of OpenJDK) | — | ⚠️ redistributing a JRE is allowed but we must ship its licence/notices and offer its source. Simpler: use the user's installed Java, or make the decompiler an optional download. |
| similar | Show fix diffs | Apache-2.0 | 3.2.1 | ✅ |

## 3. Desktop app, local API, AI & MCP

| Component | Use for | Licence (verified) | Version | Mark |
|---|---|---|---|---|
| **Tauri 2** | Desktop shell → EXE | Apache-2.0 OR MIT | 2.12.5 | ✅ |
| tauri-plugin-updater | Signed auto-updates | Apache-2.0 OR MIT | 2.14.0 | ✅ |
| @tauri-apps/api | UI ↔ Rust IPC | Apache-2.0 OR MIT | 2.12.4 | ✅ |
| **NSIS** | Windows installer (`.exe` setup) | zlib/libpng (most), LZMA module CPL-1.0 with linking permission (verified licence page) | — | ✅ **recommended installer** — generated installers are not restricted |
| **WiX Toolset** (`.msi`) | MSI installer | Source MS-RL (reciprocal); **binaries v6+/v7 require the "Open Source Maintenance Fee" EULA for organisations above $10k revenue** (verified FireGiant docs / release notes) | — | ⚠️ either pay the OSMF sponsorship or build WiX from source. Use NSIS for v1; add MSI later only if enterprise customers require it. |
| tokio | Async runtime | MIT | 1.54.1 | ✅ |
| axum / tower-http | Local API (browser mode, MCP HTTP) | MIT | 0.8.9 / 0.7.1 | ✅ |
| reqwest + rustls | Calls to LLM APIs, Git hosting APIs | MIT OR Apache-2.0 / Apache-2.0 OR ISC OR MIT | 0.13.5 / 0.23.46 | ✅ |
| **rmcp** (official MCP Rust SDK, `modelcontextprotocol/rust-sdk`) | Our MCP server | Apache-2.0 (crates.io) | 3.8.0 | ✅ |
| age | Optional encryption of workspaces | MIT OR Apache-2.0 | 0.12.1 | ✅ |
| SQLCipher (community) | Optional encrypted SQLite | BSD-3-Clause | — | ✅ keep BSD notice |
| schemars + jsonschema | Generate and validate the JSON schema every AI answer must match (any provider) | MIT / MIT | 1.2.3 / 0.60.2 | ✅ |
| async-openai | Optional helper for the OpenAI-compatible adapter | MIT | 0.42.2 | ✅ (optional) |
| genai / rig-core | Multi-provider LLM libraries | MIT OR Apache-2.0 / MIT | 0.7.1 / 0.45.0 | ⚠️ licence fine; not used for the core path (pre-1.0 churn) — doc 03 §2.3 |
| Claude Code CLI, OpenAI Codex CLI, Gemini CLI | User-installed agent CLIs we can drive headless with the user's own subscription (doc 03 §4A) | Each vendor's own terms — **we never bundle them** | — | ⚠️ user installs and logs in; their plan terms apply |
| **Ollama** | Local LLM runtime (user installs it; we connect to it) | MIT | — | ✅ we don't bundle it |
| llama.cpp | Embedded local inference (future option) | MIT | — | ✅ |
| LocalAI | OpenAI-compatible local server (alternative) | MIT | — | ✅ |
| Local model weights — e.g. **Qwen3-Coder** | Recommended local model | Apache-2.0 (verified Hugging Face card for Qwen3-Coder-30B-A3B-Instruct) | — | ✅ — check *each* model: Meta Llama and some others use custom, non-OSI licences with usage rules |
| Microsoft Presidio | PII detection *ideas / patterns* | MIT | — | ⚠️ Python — use as reference or reimplement rules in Rust; don't bundle a Python runtime |
| detect-secrets / gitleaks | Secret-pattern rules for redaction | Apache-2.0 / MIT | — | ✅ reuse rule ideas with attribution |
| sentry-rust / opentelemetry-rust | Opt-in crash reporting | MIT / Apache-2.0 | — | ⚠️ licence fine; **scrub dump data from crash reports** (doc 05 security gap) |
| WebView2 runtime | Tauri's webview on Windows | Microsoft proprietary redistributable (not open source) | — | ⚠️ standard on Win 10/11; follow Microsoft redistribution terms for offline bundles |

## 4. Frontend (IDE-like web UI)

| Component | Use for | Licence (verified) | Version | Mark |
|---|---|---|---|---|
| React / react-dom | UI framework | MIT | 19.3.1 | ✅ |
| TypeScript | Language | Apache-2.0 | 7.0.2 | ✅ |
| Vite | Build | MIT | 8.3.5 | ✅ |
| **monaco-editor** + @monaco-editor/react | The IDE code view (VS Code's editor) | MIT / MIT | 0.57.0 / 4.7.0 | ✅ ship Monaco's ThirdPartyNotices |
| shiki | Syntax highlighting in reports | MIT | 4.5.0 | ✅ |
| @tanstack/react-table, react-virtual, react-query | Million-row tables, data fetching | MIT | 9.3.1 / 3.14.23 / 5.105.0 | ✅ |
| **@xyflow/react** (React Flow) | Retention-path graph | MIT | 12.12.0 | ✅ |
| **@dagrejs/dagre** or **d3-dag** | Graph layout | MIT / MIT | 3.1.3 / 1.2.2 | ✅ **use instead of elkjs** |
| elkjs | Graph layout | **EPL-2.0 OR GPL-3.0-or-later** (npm) | 0.12.0 | ❌ avoid — weak copyleft; dagre/d3-dag cover our needs |
| **echarts** + echarts-for-react | Treemap, sunburst, timeline charts | Apache-2.0 (ships a NOTICE we must reproduce) / MIT | 6.1.0 / 3.0.6 | ✅ |
| tailwindcss | Styling (compiled at build time — no CDN) | MIT | 4.3.3 | ✅ |
| @radix-ui/* (shadcn/ui pattern) | Accessible UI primitives | MIT | 1.3.1 | ✅ |
| lucide-react | Icons | ISC | 1.61.0 | ✅ |
| **dompurify** | Sanitise any AI/markdown HTML | MPL-2.0 OR Apache-2.0 — **choose Apache-2.0** | 3.4.17 | ✅ |
| markdown-it / react-markdown | Render AI answers | MIT | 15.0.3 / 10.1.0 | ✅ |
| diff2html, diff (jsdiff) | Show proposed fix patches | MIT / BSD-3-Clause | 3.4.56 / 9.0.0 | ✅ |
| zustand, react-router, i18next | State, routing, translations | MIT | — | ✅ |

## 5. Testing, quality, security & compliance tooling (not shipped)

| Component | Use for | Licence (verified) | Mark |
|---|---|---|---|
| **Eclipse MAT** | Oracle: compare our retained sizes / dominators | EPL-2.0 | 🧪 run externally on the bench machine only |
| **HeapLens** (sachinkg12) | Oracle: second opinion on results/speed | Apache-2.0 (vendored parser COIL-0.5) | 🧪 oracle only — never vendored (doc 05) |
| **Shark** (LeakCanary) | Oracle + reference for Android HPROF quirks | Apache-2.0 | 🧪 |
| hprof-slurp (agourlay) | Oracle for fast histogram on huge dumps | Apache-2.0 | 🧪 |
| async-profiler | Generate allocation profiles for test fixtures | Apache-2.0 | 🧪 |
| JDK `jmap` / `jcmd` / OpenJDK | Produce test dumps, histogram oracle | GPL-2.0 + CE | 🧪 |
| JMH | Leak-reproducer benchmarks | GPL-2.0 (+CE) | 🧪 test code only |
| VisualVM | Manual comparison | GPL-2.0 with CE (GitHub reports NOASSERTION — confirm if ever bundled) | 🧪 |
| cargo-fuzz | Fuzz our HPROF parser | MIT OR Apache-2.0 | 🧪 |
| proptest, criterion, insta | Property tests, benchmarks, snapshot tests | MIT/Apache-2.0 | 🧪 |
| vitest, @playwright/test | UI unit + end-to-end tests | MIT / Apache-2.0 | 🧪 |
| axe-core, @axe-core/playwright | Accessibility (WCAG 2.2 AA) tests | MPL-2.0 | 🧪 fine as a test tool; don't ship modified copies |
| @modelcontextprotocol/inspector | Manually test our MCP server | custom ("SEE LICENSE IN LICENSE") | 🧪 dev-only; read its licence before use in CI |
| **cargo-deny** | Licence allow-list + advisories gate | MIT OR Apache-2.0 | 🧪 required in CI |
| cargo-audit | Vulnerability scan | Apache-2.0 OR MIT | 🧪 |
| **cargo-about** | Generate `THIRD_PARTY_NOTICES` | MIT OR Apache-2.0 | 🧪 required |
| cyclonedx-bom / Syft | SBOM generation | Apache-2.0 | 🧪 |
| Trivy | Scan release artefacts | Apache-2.0 | 🧪 |
| gitleaks | Stop secrets / dumps being committed | MIT | 🧪 |
| Semgrep CE | Static analysis | LGPL-2.1 | 🧪 tool only |

---

## 6. Avoid list (and why)

| Item | Reason |
|---|---|
| Vendoring/forking the **HeapLens engine** or its `jvm-hprof` crate | Strategic (a competitor's core, single maintainer) + non-standard COIL-0.5 licence on the parser (doc 05). Oracle only. |
| Embedding **Eclipse MAT** in the product | EPL-2.0 weak copyleft + commercial-distributor indemnity clause + needs a bundled JVM. Oracle only. |
| **elkjs** | EPL-2.0 / GPL-3.0. Use dagre or d3-dag (MIT). |
| **WiX v6+/v7 official binaries** without the OSMF sponsorship | Their EULA requires a paid sponsorship for organisations above $10k revenue. Use NSIS, or pay, or build from source. |
| Any **GPL / AGPL / SSPL / BUSL / "Commons Clause"** dependency in shipped code | Would force source disclosure or restrict commercial use. |
| **Tailwind (or anything) from a CDN at runtime** | Breaks offline use; supply-chain risk (prototype finding S10). |
| Local models with **non-OSI custom licences** (e.g. some Llama versions) as a *default* | Usage restrictions; we can let users choose them, but don't bundle/recommend by default. |
| Scraping binaries out of other products' installers/extensions | Never in the product. |

## 7. How we keep this list valid (process)

1. **Licence policy in CI** — `cargo-deny` allow-list: `MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib,
   CC0-1.0, Unlicense, MPL-2.0 (file-level, unmodified only), Unicode-3.0`. Anything else fails the build and needs a
   written exception (ADR). Same check for npm via `license-checker`-style script.
2. **Notices** — `cargo-about` + npm notice generator produce `THIRD_PARTY_NOTICES.txt`, shipped in the installer
   and shown in *Settings → About → Open-source licences*. Reproduce ECharts' and Monaco's NOTICE files.
3. **SBOM** — CycloneDX SBOM attached to every release (enterprise security reviews ask for it).
4. **Re-verify on upgrade** — licences can change between versions (e.g. relicensing); the CI gate checks the
   exact versions locked in `Cargo.lock` / `pnpm-lock.yaml`.
5. **Clean-room rule for the engine** — engineers writing `heap-core` work from the public HPROF spec and
   published algorithm papers; they may *run* MAT/HeapLens/Shark to compare outputs but not copy their code.
6. **Lawyer review** before GA of: the final notices bundle, any ⚠️ item we ship, and the product name.

## Sources
- Registries: [crates.io API](https://crates.io/api/v1/crates/tokio), [npm registry](https://registry.npmjs.org/react/latest), GitHub repository API (licence `spdx_id`) — queried 2026-10-27.
- [libgit2 COPYING](https://github.com/libgit2/libgit2/blob/main/COPYING) · [WiX LICENSE.TXT](https://github.com/wixtoolset/wix/blob/main/LICENSE.TXT) · [WiX Open Source Maintenance Fee](https://docs.firegiant.com/wix/osmf/) · [WiX releases](https://github.com/wixtoolset/wix/releases) · [Pragmatic Engineer on OSMF](https://blog.pragmaticengineer.com/creative-ways-to-fund-open-source-projects/)
- [NSIS licence](https://nsis.sourceforge.io/License) · [SQLite copyright](https://www.sqlite.org/copyright.html) · [rmcp on crates.io](https://crates.io/crates/rmcp) / [MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk)
- [Qwen3-Coder model card](https://huggingface.co/Qwen/Qwen3-Coder-30B-A3B-Instruct)
