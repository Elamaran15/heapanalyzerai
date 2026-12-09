# Heap-Analyzer AI: user guide

Heap-Analyzer AI tells you **why a Java application ran out of memory**. It reads a heap dump (`.hprof`) on your own computer, shows where memory ran out and what is holding it, and links that to your source code.

Your dump stays on your machine. Nothing is sent anywhere unless you turn on an AI connection and approve exactly what is sent.

---

## 1. Which program do I start?

There are three ways to use the product. Most people only need the first.

| I want to… | Start this | How |
|---|---|---|
| Analyse a dump with screens, code and AI help | **The desktop app** | Install it with the installer, or run the exe (§2) |
| Get a quick text or JSON summary in a terminal or script | **The CLI**: `heapai analyze` | §8 |
| Let my own AI agent (Claude Code, Codex, Cursor…) query a dump | **The MCP server**: `heapai mcp`, **with the desktop app open** | §9 |

The desktop app must be **running** for the MCP server to work, because you approve each agent session in the app.

---

## 2. Install or start the desktop app

### 2.1 As a user (installer, Windows)

1. Download the installer from a release (§2.5), or build it yourself: `target/release/bundle/nsis/Heap-Analyzer AI_0.1.0_x64-setup.exe` (in the repository root). It is produced by `pnpm tauri build`; see §2.3.
2. Run it and start **Heap-Analyzer AI** from the Start menu.
3. Windows 11 already has the WebView2 runtime the app needs.

You can also open a dump straight from Explorer with **Open with → Heap-Analyzer AI**, or from a terminal:

```bash
heap-analyzer-ai.exe C:\dumps\app.hprof --sources C:\code\my-service
```

### 2.1a As a user (macOS)

1. Download `Heap-Analyzer.AI_<version>_universal.dmg` from a release (§2.5). It runs on Apple Silicon and Intel Macs with macOS 10.15 or later. To build it yourself, `pnpm tauri build` on a Mac puts it in `target/release/bundle/dmg/`.
2. Open the `.dmg` and drag **Heap-Analyzer AI** to Applications.
3. The app is not signed or notarized by Apple yet, so Gatekeeper blocks the first launch. Allow it once:
   - macOS 15 or later: open the app, then choose **System Settings → Privacy & Security → Open Anyway**;
   - macOS 14 or earlier: right-click the app, choose **Open**, then **Open** again;
   - or from a terminal: `xattr -dr com.apple.quarantine "/Applications/Heap-Analyzer AI.app"`.

To open a dump from a terminal:

```bash
open -a "Heap-Analyzer AI" --args ~/dumps/app.hprof --sources ~/code/my-service
```

### 2.2 As a developer (from the source tree)

One-time setup: Rust stable, Node 24, pnpm 12, and the MSVC build tools (Windows) or the Xcode Command Line Tools (macOS, `xcode-select --install`). Then:

```bash
cd apps/desktop
```

```bash
pnpm install
```

```bash
pnpm tauri dev
```

`pnpm tauri dev` starts the UI dev server and the real Rust app together, with hot reload.

### 2.3 Build the app yourself

```bash
cd apps/desktop
```

```bash
pnpm tauri build
```

That builds the NSIS installer on Windows, or the `.app` and `.dmg` on macOS (`target/release/bundle/macos/` and `dmg/`). Use `pnpm tauri build --no-bundle` for just the exe, with the UI embedded.

> Never build the app with plain `cargo build --release`. That exe would try to load the UI from a dev server and show "can't reach this page". A build guard stops it.

**To copy the app to another PC**, build everything in one go from the repository root:

```bash
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

`target\package\` then holds `heap-analyzer-ai.exe` (runs without installing), the `*-setup.exe` installer (no admin needed), the `heapai.exe` CLI and `SHA256SUMS.txt`. Copy the exe to the other PC and double-click it. It needs WebView2, which Windows 10 and 11 include. Windows may warn that the exe is unsigned (More info → Run anyway), and a company policy may block it outright.

### 2.4 Try the UI without a dump (demo mode)

```bash
cd apps/desktop
```

```bash
pnpm dev
```

Open http://localhost:1420 in a browser. A built-in fake engine serves a realistic out-of-memory incident, so you can explore every screen. `?mock=empty` shows the welcome screen, and `?mock=big` shows a very large dump. This mode is for development only and is not part of the shipped app.

### 2.5 Download a release (no build tools)

Each version tag (`v*`) is built by CI and attached to the repository's **Releases** page on GitHub:

| File | What it is |
|---|---|
| `Heap-Analyzer AI_<version>_x64-setup.exe` | The installer (§2.1) |
| `heap-analyzer-ai.exe` | The desktop app as a single portable exe. No install: run it from any folder |
| `heapai.exe` | The CLI and MCP server (§8, §9) |
| `Heap-Analyzer.AI_<version>_universal.dmg` | The macOS app, for Apple Silicon and Intel (§2.1a). Releases after v0.1.0 |
| `heapai-macos-arm64`, `heapai-macos-x64` | The CLI and MCP server for Apple Silicon and Intel Macs |
| `SHA256SUMS.txt` | Checksums for the files above |

Check a download against `SHA256SUMS.txt` before running it:

```powershell
Get-FileHash .\heap-analyzer-ai.exe -Algorithm SHA256
```

```bash
shasum -a 256 Heap-Analyzer.AI_*_universal.dmg   # macOS
```

- **WebView2.** The portable exe needs the WebView2 runtime. Windows 11 has it; on older machines install it, or use the installer, which downloads it when missing.
- **SmartScreen.** The builds are not code-signed yet, so Windows may say "Windows protected your PC". If the checksum matches, choose **More info → Run anyway**.
- **Gatekeeper (macOS).** The app and CLI are not signed or notarized by Apple. Allow the app once as in §2.1a. A CLI downloaded in a browser is quarantined and not executable: `chmod +x heapai-macos-arm64 && xattr -d com.apple.quarantine heapai-macos-arm64`.
- **Company policy.** Managed laptops often block unsigned exes (AppLocker, WDAC, antivirus). Ask your IT team to allow it; don't try to work around the policy.

---

## 3. Get a heap dump

| Situation | Command |
|---|---|
| The JVM is running | `jcmd <pid> GC.heap_dump C:\dumps\app.hprof` |
| Catch the next OutOfMemoryError | Start the JVM with `-XX:+HeapDumpOnOutOfMemoryError -XX:HeapDumpPath=C:\dumps` |
| Test without a JVM | `py testing\harness\synth_hprof.py out.hprof --nodes 100000` |

The app accepts:
- `.hprof`;
- `.hprof.gz`;
- a `.zip` or `.tar.gz` that contains one dump.

For other formats it explains what the file is. IBM PHD files and non-heap files get a clear message instead of a crash.

> A heap dump can contain passwords, tokens and personal data. Treat it like a database backup. Never attach it to a public ticket or commit it to git.

---

## 4. Open a dump

1. On the welcome screen, **drop the `.hprof` file** onto the window, or click to pick it.
2. The **progress** screen shows each stage: checking, extracting, hashing, reading, indexing, threads and sizes. **Cancel** stops it at any time.
3. Before indexing, the app compares the dump's estimated memory need with your free RAM, and warns you if it may not fit.
4. As soon as the crash site is known, it is shown, even before the rest finishes.

Opening the same dump again is fast. The app remembers it by its content hash and reuses the earlier work.

The **dump card** next to the incident story shows the file size, JVM version, main class and ID size.

---

## 5. Connect your source code (optional, recommended)

With your code connected, every stack frame and finding opens at the real line in your source.

On the welcome screen's **Sources** panel:

| Button | Use it for |
|---|---|
| **Add folder** | A local checkout |
| **Add git repository** | An HTTPS URL plus a branch, tag or commit. Private repositories need a personal access token, which is stored in the system credential store (Windows Credential Manager or the macOS Keychain), never in a file. Offline mode must be off |
| **Add archive** | A `.zip` or `.tar.gz` of the sources |

When several sources are added, the **order is the priority**: for each class, the first source that has it wins. Reorder or remove sources at any time. The list is remembered for every dump you open.

Nothing from a source is ever run. The app only reads `.java` files.

---

## 6. The screens

The activity bar on the left switches between views. **Ctrl+1** to **Ctrl+5** jump to the first five.

| View | Shortcut | What it tells you |
|---|---|---|
| **Incident story** | Ctrl+1 | The headline: what ran out, on which thread, at which line. Also memory and threads at a glance, and the next steps to take |
| **Threads** | Ctrl+2 | Every thread, with threads that have an identical stack grouped together. Expand one to see its call tree, folded library frames and local variables. The **flow map** shows how the threads relate |
| **Code** | Ctrl+3 | Your source in an editor, with the crash line and the stack frames marked. Use **go to definition** and **find references**; each result shows how confident the match is |
| **Memory** | Ctrl+4 | The class histogram (count, shallow and retained size, rolled up by package) and the **dominator tree**: what keeps what alive |
| **Findings** | Ctrl+5 | The leaks and waste the detectors found, by severity |
| **AI assistant** | (activity bar) | AI connections, the chat and the AI summary (§7) |
| **Glossary** | palette | Plain-language explanations of terms such as *retained size* and *GC root* |

### Findings

Each finding has a severity, a plain title, the retained size, and evidence you can click. The detectors look for:
- the crash site;
- data read fully into memory;
- duplicated per-key data;
- inner classes capturing their outer object;
- growing static collections;
- engine waste;
- client churn (clients created over and over);
- thread-local leaks.

Open a finding to see:
- **why it is kept alive:** the shortest paths from a GC root, as a graph or a table;
- **where it is in your code;**
- **a suggested fix.**

You can **dismiss** a finding you've reviewed. **Export** creates a report (§6.2).

### 6.1 Useful keys

| Key | Does |
|---|---|
| **Ctrl+K** (or Ctrl+Shift+P) | Command palette: search threads, frames, classes and commands |
| **Alt+←** / **Alt+→** | Back and forward through what you selected |
| **Ctrl+B** | Show or hide the side panel |
| **Ctrl+Shift+M** | Switch between **Plain** (explanations first) and **Expert** (raw detail) |

### 6.2 Reports

In **Findings**, click **Export**:

1. Pick a **format**:
   - HTML report;
   - GitHub or Azure DevOps Markdown;
   - Linear;
   - Jira;
   - values CSV.
2. Pick an **audience**:
   - **Internal**;
   - **Customer-safe**;
   - **Executive**.
3. Check the **preview**. It shows how many values were masked, and why.
4. Click **Save…** and choose where to save. Files are only ever written where you choose in the Save dialog.

HTML reports are self-contained. They have no scripts and load nothing from the internet.

### 6.3 Privacy controls

| Control | Where |
|---|---|
| **Masked values** | Secrets and personal data inside the dump (passwords, JWTs, card numbers, IBANs, emails, phone numbers…) are masked everywhere by default |
| **Reveal** | Reveal one value in the object inspector when you really need it. Every reveal is written to the audit log |
| **Offline mode** | The badge in the status bar. Offline is **on by default**: no git fetch and no remote AI. Local models still work |
| **Delete analysis** | Ctrl+K → "Delete this analysis securely…" wipes everything the app stored for this dump |
| **Auto-clean** | Analyses older than 30 days are removed automatically |

The app's own data lives in `%LOCALAPPDATA%\HeapAnalyzerAI` on Windows and `~/Library/Application Support/HeapAnalyzerAI` on macOS. The dump file itself is never copied unless it was an archive.

---

## 7. Use AI (optional)

AI is **off** until you add a connection. You can use:

| Connection | You need |
|---|---|
| **Anthropic** (Claude API) | An API key |
| **OpenAI-compatible** | An API key and, for other providers, a base URL |
| **Local model** (OpenAI-compatible, for example Ollama or LM Studio) | A base URL on this computer. Works in offline mode. You still approve the first send: the app cannot tell whether the program on that port is your model server |
| **Claude Code** or **Codex** CLI | The CLI installed and signed in; found on PATH automatically (on macOS also in `~/.local/bin` and Homebrew's folders, which apps opened from Finder do not see on PATH). Uses your plan quota |

Gemini CLI is not offered: its tools can only be narrowed, never switched off, so it could read files on your
computer. Use a Gemini API key through **OpenAI-compatible** instead.

### Set up a connection

1. Open **AI assistant**, then add a connection.
2. Choose the kind, label and models, and optionally a price per million tokens. The price enables the **budget**.
3. The app runs a **no-data check** to see what the connection can do.
4. API keys are stored in the system credential store (Windows Credential Manager or the macOS Keychain).
5. Turn offline mode off for remote providers.

### What AI does

| Task | Where |
|---|---|
| **Assess findings** | Findings: the AI checks each finding against the evidence and labels it *likely real*, *likely by design* or *needs more info* |
| **Chat** | AI assistant → "Ask about this dump". Use **+ Add finding** to focus the question on specific findings |
| **AI summary** | AI assistant: a short incident story you can share |

### You always see what is sent

Before anything goes out, the **egress preview** shows:
- the destination and model;
- the privacy level:
  - **Summaries**: sizes and class names only;
  - **Redacted**: values with secrets masked;
  - **Full**: real values; you must type the destination's name to confirm;
- how many values were masked, and how many looked like hidden instructions;
- the token estimate, the cost, and your remaining budget;
- **View evidence sent**: the exact text, byte for byte.

Nothing is sent until you approve. You can remember consent for that connection, model and level. Every request is written to the audit log first; if that fails, nothing is sent.

Every AI claim must cite evidence from the dump. A claim without a valid citation is rejected, so the AI can't present guesses as facts. The AI cannot ask the app for more data by itself; each question sends only what you previewed.

### Every AI follows the same playbook

Whichever provider you use, the app sends the same rules for reading an out-of-memory dump, with worked examples,
before the evidence. Each saved answer records the playbook version it was made under.

During a review the AI may also **suggest suspects the findings missed**. The engine checks each suggestion against
the dump itself:
- a confirmed one appears in Findings, after the engine's own findings, marked **Suggested by AI · confirmed by the
  engine**, with the engine's figures (never the AI's);
- a rejected one goes into a collapsed list, **AI suggestions the engine rejected**, with the engine's reason.

The AI cannot remove or downgrade an engine finding. A *likely real* label needs at least one claim the evidence
states directly; otherwise it is shown as *needs more info*.

---

## 8. Command line: `heapai analyze`

Build it once:

```bash
cargo build --release -p heapai
```

Then:

```bash
target/release/heapai analyze C:\dumps\app.hprof
```

```bash
target/release/heapai analyze C:\dumps\app.hprof --json --top 50
```

It prints the summary, crash site, threads and top classes. The CLI opens dumps through the same pipeline as the app, so it also accepts `.gz`, `.zip` and `.tar.gz` dumps.

---

## 9. Let your AI agent query a dump: `heapai mcp`

1. Build `heapai` (§8), and **start the desktop app**.
2. Register the server with your agent. Only dumps inside the `--allow-dir` folders can be opened:

   ```bash
   claude mcp add heap-analyzer-ai -- C:\path\to\heapai.exe mcp --allow-dir C:\dumps
   ```

   On macOS, use the path of `heapai-macos-arm64` (or your own build) and a folder such as `~/dumps`.

   Inside this repository, `.mcp.json` already registers it for `testing/dumps`.
3. Ask your agent about a dump. On its first tool call, the desktop app shows a prompt:
   - **Deny**;
   - **Allow summaries**: no raw text from the heap; thread names are hashed;
   - **Allow redacted values**: values with secrets masked.
4. Your answer holds for that agent session. Every call is audited.

Tools available to the agent:
- `analyze_dump`, `get_crash_site`, `get_histogram`, `get_threads`;
- `list_findings`, `get_finding`;
- `check_claim`: the engine checks a suspect the agent wants to name, and answers *confirmed* with its own figures
  or *rejected* with the reason.

Prompts available to the agent:
- `analyze_oom`: the same playbook the app uses, the order of tools to call, and the rule to check every suspect
  with `check_claim` before stating it. Start here;
- `review_finding`: the playbook for one finding.

All tools are read-only. If the app is closed, the agent is told to open it and retry.

### Use Claude Desktop (or Cursor) with Heap-Analyzer AI

1. In Claude Desktop, open **Settings → Developer → Edit Config**. This opens `claude_desktop_config.json`.
2. Add the server, with your own paths:

   ```json
   {
     "mcpServers": {
       "heap-analyzer-ai": {
         "command": "C:\\path\\to\\heapai.exe",
         "args": ["mcp", "--allow-dir", "C:\\dumps"]
       }
     }
   }
   ```

   Cursor reads the same `mcpServers` block from `.cursor/mcp.json` in a project, or `~/.cursor/mcp.json`.
3. Restart Claude Desktop, and start the Heap-Analyzer AI app.
4. In a chat, pick the **analyze_oom** prompt from the attachment menu, give it the dump path, and send.
5. Approve the session in the app when it asks.

Your own Claude subscription runs the analysis; no API key is needed. **What the tools return goes to the
client's cloud model**, at the level you approved (summaries or redacted values). Heap-Analyzer AI sends nothing
itself.

---

## 10. Troubleshooting

| Problem | Fix |
|---|---|
| "Can't reach this page" in the app window | The exe was built with plain cargo. Rebuild with `pnpm tauri build` |
| The dump won't open or says it is damaged | Read the message: it names the problem (truncated, gzip of a non-dump, PHD format…). A truncated dump still shows partial results |
| "Not enough memory" warning | Close other programs, or analyse on a machine with more RAM. A dump needs RAM roughly proportional to its object count |
| The git source is refused | Turn offline mode off in the status bar, and check the URL is HTTPS |
| No code at the crash line | Add the right source (§5), and check that its branch matches the deployed version |
| The AI says "Turn on an AI connection first" | Add and enable a connection in AI assistant |
| The AI request is refused as over budget | Raise the budget in AI assistant, or use a local model |
| The MCP agent says to open the app | Start the desktop app, then retry the agent's request |
