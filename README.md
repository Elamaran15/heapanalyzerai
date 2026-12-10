<div align="center">

<img src="docs/images/readme/banner.svg" alt="Heap-Analyzer AI: OutOfMemoryError? Find the line." width="900">

**Find out why your Java application ran out of memory, on your own computer, linked to your own code.**

[![CI](https://github.com/Elamaran15/heapanalyzerai/actions/workflows/ci.yml/badge.svg)](https://github.com/Elamaran15/heapanalyzerai/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Elamaran15/heapanalyzerai?include_prereleases)](https://github.com/Elamaran15/heapanalyzerai/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
![Platform](https://img.shields.io/badge/desktop-Windows%20%7C%20macOS-informational)
![Engine](https://img.shields.io/badge/engine-Rust-orange)
![Network](https://img.shields.io/badge/network%20port-none-3f4c2b)

[Download](#install) · [Quick start](#quick-start) · [How it works](#how-it-works) · [Features](#features) · [Build from source](#build-from-source) · [User guide](docs/USER-GUIDE.md) · [Contributing](CONTRIBUTING.md)

<img src="docs/images/readme/demo.gif" alt="Open a heap dump with your source code, see which thread ran out of memory and what filled it, then jump to the exact line" width="900">

<sub>A real 3.6 GB dump: open it, read the cause, land on the line.</sub>

</div>

Heap-Analyzer AI reads a JVM heap dump (`.hprof`), tells you in plain words **which thread ran out of memory and
why**, shows what is holding the memory, and opens the exact line in your source code. It has its own heap engine
written in Rust, an IDE-style desktop app, a command-line tool for scripts and CI, and a read-only MCP server so the
AI agent you already use (Claude Code, Codex, Cursor…) can query a dump.

**Your dump never leaves your machine.** The app opens no network port, starts in offline mode, and AI is optional:
nothing is sent unless you connect an AI and approve exactly what goes out.

> [!TIP]
> **New in 0.3.0:** reopening a dump loads the whole saved analysis, every screen complete, in seconds. Code links in
> the AI report now open the cited file at the cited line, and dialogs open centred.
> [All releases](https://github.com/Elamaran15/heapanalyzerai/releases)

## How it works

<p align="center">
<img src="docs/images/readme/how-it-works.svg" alt="A heap dump is read by the Rust engine; leak detectors rank findings; with your source code they become an incident story that points at the line. Optionally your AI explains it: you approve what is sent, and every claim is checked against the dump." width="900">
</p>

1. **Open a dump** (`.hprof`, `.gz`, `.zip`, `.tar.gz`) and, if you like, your source code: a folder, a git repository or an archive.
2. **The engine reads every object** on your computer and the leak detectors rank what is holding the memory.
3. **The incident story** names the thread that ran out of memory, what filled it, and the line in your code.
4. **AI is optional.** Connect one and it explains the findings and how to fix them. You approve what is sent, and the engine checks every claim it makes against the dump.

## Features

<table>
<tr>
<td width="50%"><img src="docs/images/readme/cause.gif" alt="The incident story highlights the thread that ran out of memory and the 2.0 GB database result that filled it"></td>
<td width="50%"><img src="docs/images/readme/code.gif" alt="Clicking the crashed frame opens the source at the allocating line, next to the frame's values"></td>
</tr>
<tr>
<td><b>Find the cause.</b> The thread that crashed, the frame that was allocating, and the objects responsible, in one readable page.</td>
<td><b>Jump to the line.</b> Frames open in a Monaco editor at the allocating line, with the frame's values beside it.</td>
</tr>
<tr>
<td><img src="docs/images/readme/consent.gif" alt="Before anything is sent, a dialog shows what will go to the AI: summaries, redacted or full values, the token estimate and the budget"></td>
<td><img src="docs/images/readme/report.gif" alt="The AI report tags each claim Observed or Inferred; clicking its code link opens the cited line"></td>
</tr>
<tr>
<td><b>Approve what is sent.</b> Pick summaries, redacted or full values and see the cost before anything leaves. Cancel and nothing was sent.</td>
<td><b>AI claims you can check.</b> Each claim is tagged Observed or Inferred, checked against the dump, and links to the code it cites.</td>
</tr>
</table>

| | |
|---|---|
| **Incident story** | The thread that crashed, the frame that was allocating, and the objects responsible, in one readable page. |
| **Leak detectors** | Findings ranked by severity, each with evidence and fix guidance: oversized buffers, growing static collections, caches, and more. |
| **Memory views** | Class histogram, dominator tree, retained sizes and the shortest path from a GC root. |
| **Threads** | Every thread's stack with the local variables of each frame and how much memory each one keeps alive. |
| **Your code, side by side** | Point it at your project folder, a git URL or an archive; frames open in a Monaco editor with go-to-definition. Works with any layout (Maven, Gradle, multi-module, generated sources). |
| **Optional AI** | Use Claude Code or Codex CLI if installed, an Anthropic, OpenAI-compatible or Google Gemini API key, or a local model. You see an exact preview of what is sent, with values masked, and every AI claim is checked against the dump. |
| **Fast reopen** | The first open saves the whole analysis next to the dump; opening it again loads it complete in seconds, every screen included. |
| **Reports** | Sanitised HTML and Markdown for GitHub, Azure DevOps, Linear or Jira. |
| **CLI and MCP** | `heapai analyze` for terminals and CI; `heapai mcp` exposes read-only tools to any MCP client. |

<details>
<summary><b>More screens</b>: threads, flow map, memory, findings and fast reopen</summary>
<br>

<table>
<tr>
<td><img src="docs/images/threads.png" alt="Threads view with frames and retained memory"></td>
<td><img src="docs/images/code.png" alt="Code view: call stack, source with the allocating line, and frame values"></td>
</tr>
<tr>
<td align="center">Threads, frames and what each one keeps alive</td>
<td align="center">The allocating line in your code, with live frame values</td>
</tr>
<tr>
<td><img src="docs/images/flow-map.png" alt="Flow map: every request thread merged into one call graph by entry point"></td>
<td><img src="docs/images/memory.png" alt="Memory view: class histogram and dominator tree with retained sizes"></td>
</tr>
<tr>
<td align="center">All request threads merged into one call graph</td>
<td align="center">Class histogram and dominator tree</td>
</tr>
<tr>
<td><img src="docs/images/findings.png" alt="Findings ranked by severity with evidence"></td>
<td><img src="docs/images/cache-reopen.png" alt="A 3.6 GB dump reopened from its saved analysis, with every finding ready"></td>
</tr>
<tr>
<td align="center">Findings ranked by severity, with evidence and fixes</td>
<td align="center">A 3.6 GB dump reopened complete in about 10 seconds (first open: about 35 minutes on an 8 GB laptop)</td>
</tr>
</table>

</details>

## Install

### Desktop app (Windows 10/11)

1. Download `Heap-Analyzer.AI_<version>_x64-setup.exe` from the [latest release](https://github.com/Elamaran15/heapanalyzerai/releases/latest).
2. Run it and start **Heap-Analyzer AI** from the Start menu. Windows 11 already has the WebView2 runtime it needs.

Each release also contains a portable `heap-analyzer-ai.exe`, the `heapai.exe` CLI, and `SHA256SUMS.txt`. Builds are not
code-signed yet, so Windows SmartScreen may ask you to confirm the first run; check the checksum if you want to be sure:

```powershell
Get-FileHash .\heapai.exe -Algorithm SHA256
```

Releases after v0.1.0 also carry a build attestation, which proves the file was built by this repository's release
workflow from the tagged commit. With the [GitHub CLI](https://cli.github.com/):

```powershell
gh attestation verify .\heapai.exe -R Elamaran15/heapanalyzerai
```

### Desktop app (macOS)

From v0.2.0, releases include a universal `.dmg` that runs on Apple Silicon and Intel Macs (macOS 10.15 or later).

1. Download `Heap-Analyzer.AI_<version>_universal.dmg` from the [latest release](https://github.com/Elamaran15/heapanalyzerai/releases/latest).
2. Open it and drag **Heap-Analyzer AI** to Applications.
3. The app is not signed or notarized by Apple yet, so Gatekeeper blocks the first launch. Allow it once:
   - macOS 15 or later: open the app, then choose **System Settings → Privacy & Security → Open Anyway**.
   - macOS 14 or earlier: right-click the app in Applications, choose **Open**, then **Open** again.
   - Or, from a terminal: `xattr -dr com.apple.quarantine "/Applications/Heap-Analyzer AI.app"`

Before you allow it, check the download against `SHA256SUMS.txt` from the same release:

```bash
shasum -a 256 Heap-Analyzer.AI_*_universal.dmg
gh attestation verify Heap-Analyzer.AI_*_universal.dmg -R Elamaran15/heapanalyzerai
```

The release also has the CLI for each architecture: `heapai-macos-arm64` (Apple Silicon) and `heapai-macos-x64` (Intel).
A browser download is quarantined and not executable, so after checking its checksum:

```bash
chmod +x heapai-macos-arm64 && xattr -d com.apple.quarantine heapai-macos-arm64
./heapai-macos-arm64 analyze app.hprof
```

<details>
<summary><b>How the macOS build is tested</b></summary>
<br>

Every pull request runs the Rust and UI tests and the linter on a macOS runner.
Every release also smoke-tests the files it is about to publish, on macOS:

- `heapai-macos-arm64`, and `heapai-macos-x64` under Rosetta, analyze a synthetic dump and must report its exact object
  counts.
- The app is installed from the `.dmg`. Its binary must contain both architectures and its ad-hoc signature must verify.
- Launched on the dump, the app must still be running 20 seconds later, with its MCP approval socket open. The screenshot
  below comes from that check.

<img src="docs/images/macos.png" alt="Heap-Analyzer AI on macOS, launched from the release .dmg, showing the incident story for a synthetic dump" width="600">

</details>

### CLI only (Windows, macOS, Linux)

Download `heapai.exe` or `heapai-macos-*` from a release, or build it with Rust (CI tests it on Linux, Windows and
macOS):

```bash
cargo install --git https://github.com/Elamaran15/heapanalyzerai heapai
```

## Quick start

**1. Get a heap dump** from the JVM that has the problem:

```bash
# from a running process (find the pid with: jcmd -l)
jcmd <pid> GC.heap_dump /tmp/app.hprof

# or have the JVM write one automatically when it runs out of memory
java -XX:+HeapDumpOnOutOfMemoryError -XX:HeapDumpPath=/tmp/ -jar app.jar
```

Compressed dumps (`.hprof.gz`, `.zip`, `.tar.gz`) open directly.

**2. Open it.** Start the app and choose **Open heap dump**, or from a terminal:

```powershell
heap-analyzer-ai.exe C:\dumps\app.hprof --sources C:\code\my-service
```

```bash
# macOS
open -a "Heap-Analyzer AI" --args ~/dumps/app.hprof --sources ~/code/my-service
```

`--sources` is optional; it links frames and classes to your code. You can also add or change source folders in the app.

**3. Or use the CLI** for a quick summary in a terminal or a CI job:

```bash
heapai analyze app.hprof          # readable text
heapai analyze app.hprof --json   # machine-readable
```

**4. Or ask your AI agent.** Register the read-only MCP server (the desktop app must be running; you approve each
agent session in it):

```bash
claude mcp add heap-analyzer-ai -- heapai mcp --allow-dir /path/to/dumps
```

Only dumps inside `--allow-dir` folders can be opened.

## Privacy and security

- **Local first.** The app opens no network port. The UI talks to the engine only through Tauri IPC.
- **Offline by default.** Nothing goes out until you turn offline mode off and connect an AI.
- **You approve every send.** The AI screen shows exactly what will be sent, with secrets and personal values masked, and asks before each run.
- **Heap content is untrusted.** Strings from a dump are never rendered as HTML and are labelled as untrusted when passed to an AI.
- **Bounded parsing.** Every engine read is bounds-checked; a malformed or hostile dump returns an error instead of crashing.

Found a vulnerability? Please report it privately; see [SECURITY.md](SECURITY.md).

## Build from source

| Tool | Version | Needed for |
|---|---|---|
| [Rust](https://rustup.rs) | stable | engine, CLI, desktop backend |
| [Node.js](https://nodejs.org) | 24.x | desktop UI |
| [pnpm](https://pnpm.io) | 12.15.0 (`npm i -g pnpm@12.15.0`) | desktop UI |
| MSVC build tools + WebView2 | Windows only | desktop app |
| Xcode Command Line Tools (`xcode-select --install`) | macOS only | desktop app, CLI |

```bash
git clone https://github.com/Elamaran15/heapanalyzerai.git
cd heapanalyzerai

# CLI and MCP server
cargo build --release -p heapai
./target/release/heapai analyze path/to/app.hprof

# Desktop app
cd apps/desktop
pnpm install
pnpm tauri dev                 # run it with hot reload
pnpm tauri build               # Windows: installer in target/release/bundle/nsis/
                               # macOS: .app and .dmg in target/release/bundle/macos/ and dmg/
pnpm tauri build --no-bundle   # just the exe, UI embedded
```

> Build the desktop app with `pnpm tauri build`, not plain `cargo build --release`: without the Tauri CLI the exe
> looks for the UI on the dev server and shows "can't reach this page".

Want to try the UI without a dump? `pnpm dev` in `apps/desktop` serves it in a browser with built-in sample data.

Run the tests:

```bash
cargo test --workspace         # engine, CLI, AI and desktop backend
cd apps/desktop && pnpm test   # UI unit tests
cd apps/desktop && pnpm e2e    # end-to-end tests (Playwright)
```

## Project layout

```
crates/heap-core     HPROF parser, object index, size model, retention, leak detectors, threads, crash site
crates/heap-ingest   opening dumps and archives, workspaces, git and archive sources
crates/code-index    Java source indexing and navigation
crates/ai-core       AI providers, playbook, consent, budget and checked claims
crates/privacy       masking, egress cleaning, audit log
crates/report        HTML / Markdown / CSV reports
crates/heapai        the `heapai` CLI and MCP server
apps/desktop         Tauri 2 shell (src-tauri/) and React + Monaco UI (src/)
docs/                user guide, architecture, developer guide, ADRs
```

## Documentation

- [User guide](docs/USER-GUIDE.md): installing, opening dumps, connecting sources and AI, the CLI and MCP server
- [Architecture](docs/ARCHITECTURE.md): crates, data flows and trust boundaries
- [Developer guide](docs/DEVELOPER-GUIDE.md): running, debugging, testing and changing the code
- [Architecture decisions](docs/adr/)

## Contributing

Bug reports, ideas and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first; it covers the build,
the tests, and the few hard rules (for example: never commit a heap dump, and new dependencies must have permissive
licences).

## Author

Built by **Elamaran E** ([@Elamaran15](https://github.com/Elamaran15)).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you explicitly state otherwise, any contribution you submit for inclusion in this project, as
defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
