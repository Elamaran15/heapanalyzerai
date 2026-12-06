# E: AI connections, egress consent, cost, claims, assessments, chat — design

**Status:** decided by the E session per the roadmap and PRD (no blocking founder questions). **Date:** 2026-11-06.
**Authority:** [roadmap](2026-10-30-mvp-completion-roadmap-design.md) §3 row E, §5; [PRD](../../04-PRD.md) FR-AI-01…14, 18, FR-SEC-04, §9; [doc 03](../../03-ARCHITECTURE-TECH-STACK.md) §4, §4A.

## 1. Scope and split

Two PRs, each complete and green:

| PR | Delivers | FRs |
|---|---|---|
| **E1** | Connections (API key: Anthropic, OpenAI-compatible; local model; Claude Code and Codex CLI; MCP pointer), capability probe and tiers, model per task, offline gate, egress preview and consent, privacy levels, audit, cost estimate, budget with hard stop, schema-enforced claims with a validator and one repair round, assessments per finding, "AI-generated" labels, overrides | FR-AI-01…07, 10…14, 18, FR-SEC-04 |
| **E2** | Chat (context chips, streaming on API paths, citations, per-analysis history that can be deleted), incident-story enhancement, in-process typed tools for Full-agent connections | FR-AI-08, 09 (and the tool loop half of FR-AI-06) |

Out (GA/Should, per PRD): Gemini, Azure AD/Bedrock/Vertex auth, fix diffs (FR-AI-15+), quality-badge corpus runs (FR-AI-19 is S: we show
only *Compatible* after a passing probe, *Untested* otherwise), org policy (FR-AI-20).

## 2. Architecture

New crate **`crates/ai-core`** (doc 03 §8 name), depending on `heap-core`, `privacy`, `serde_json`, `reqwest` (blocking, rustls
with the `ring` provider, Windows certificate store via `rustls-platform-verifier`) and `keyring` (Windows Credential Manager).
It does all AI work; the Tauri app adds one module `src-tauri/src/ai.rs` with thin commands that own the state.

| Module | Job |
|---|---|
| `conn` | `Connection {id, label, kind, base_url, models {assessment, chat, summary}, price {in, out per Mtok}?, tier?, probe_note}`; stored in `<data root>/ai/connections.json` with the active id. Never holds a key. |
| `secret` | API keys in the OS keychain: service `HeapAnalyzerAI-ai`, user = connection id. Tests use keyring's mock store. |
| `http` | The one place that sends HTTP. Checks `privacy::net_allowed()` for any non-loopback host; loopback hosts bypass proxies (`no_proxy`) so a local model never leaves the machine; redirects are off; 120 s timeout. |
| `wire` | Request builders and response parsers for Anthropic Messages and OpenAI-compatible chat completions. Pure, unit-tested without a network. |
| `cli` | Detects `claude` / `codex` on PATH, builds the locked-down command (fixed, reviewed argv; test bans `bypassPermissions`, `danger-full-access`, `--dangerously-*`), runs it in an empty scratch dir with the prompt on stdin, a time cap, and kills the process tree on cancel or timeout. |
| `pack` | Builds the evidence pack from findings at a privacy level and records what is citable. |
| `claims` | Claim types, the JSON schema, and the mechanical validator. |
| `assess` | Assessment prompt, output schema, display rules. |
| `cost` | Token estimate (chars / 4) and price maths. |
| `store` | Per-analysis `ai.json` in the dump's workspace: spent, budget, consents, assessments, overrides (E2: chat history). D's secure delete and purge remove it with the workspace. |

### Connection paths (FR-AI-02…05)

- **Anthropic API** — `POST {base}/v1/messages`, `x-api-key`, `anthropic-version: 2026-10-21`, answers via
  `output_config.format = {type: json_schema, schema}`. On `api.anthropic.com` we also send `fallbacks: "default"` with
  `anthropic-beta: server-side-fallback-2026-07-01` so a refusal is retried server-side; a final `stop_reason: refusal` is an error.
  Default models (config, refreshed per release): `claude-opus-5-5` for assessment and chat, `claude-haiku-5-5` for summary; prices
  from the bundled table (`$4/$20`, `$2/$10` Sonnet 5.5, `$0.10/$0.50` Haiku 5.5 per Mtok). Users can edit models and prices.
- **OpenAI-compatible** (OpenAI, gateways, and **local models**: Ollama, LM Studio, llama.cpp, vLLM) — `POST {base}/chat/completions`,
  `Authorization: Bearer` when a key is set. The JSON answer is asked for in the system prompt and the first JSON object of the reply
  is parsed (works on every server; no `response_format` dialect differences). No default model ids: the user types them.
- **Claude Code CLI** —
  `claude -p --tools "" --strict-mcp-config --mcp-config <scratch>/mcp.json --settings <scratch>/settings.json --output-format json --json-schema <schema> --max-turns 3`
  where `mcp.json` is `{"mcpServers":{}}` and `settings.json` is `{"disableAllHooks":true}`. Not `--bare`: it reads only `ANTHROPIC_API_KEY`, never the
  subscription login this path exists for. E1 gives the CLI **no tools at all** (stricter than "only our MCP tools"); all evidence is in
  the prompt. Answer from `structured_output`, else `result` parsed as JSON.
- **Codex CLI** — `codex exec --sandbox read-only --skip-git-repo-check -C <scratch> -c mcp_servers={} --output-schema <scratch>/schema.json -o <scratch>/answer.json -`.
- **Your own agent (MCP)** — the panel explains `heapai mcp --allow-dir <folder>` (sub-project G); no AI settings needed.

Agent CLIs: the scratch dir is a fresh empty temp dir per run, deleted afterwards. Time cap 180 s, turns 3. They show
"uses your plan quota" instead of dollars. Offline mode blocks them (their provider is remote); loopback connections keep working.

### Capability probe and tiers (FR-AI-18)

A no-data probe (≤ 30 s total), audited in the global log, run on Save/Enable:
1. *tools*: one request with a `ping` tool and an instruction to call it (`tool_choice: auto`); a tool call → tools OK.
2. *json*: one request asking for `{"ok": true}` under our schema path; a parseable, valid answer → JSON OK.

Tier: tools + JSON → **Full agent**; JSON only → **Single-shot**; neither → **Chat only**. Anthropic connections and passing CLIs are
Full agent. Chat-only connections cannot run assessments (the button explains why). Shortcut: the ≥ 64k context rule is not
measured; E2 revisits when the tool loop needs it. Probe errors map to an exact fix (401/403 → "the key was refused", connection
refused → "is the local server running?", CLI "login"/"auth" in stderr → "run `claude` once in a terminal to log in", unknown flag →
"update Claude Code / Codex CLI").

## 3. Privacy levels, evidence pack and egress (FR-AI-01, 10, FR-SEC-04)

Levels: **Summaries only**, **Redacted** (default for cloud), **Full values** (per analysis; the user types the destination name to
confirm; local connections default to it without the typing step). Off is "no active connection".

The pack (JSON, the exact text that is sent) holds, per non-crash-site finding: id, detector, severity, plain title, retained bytes,
evidence (class/field/frame names, counts, object ids), fix summary; plus the crash site (thread serial, frames) and up to 40 code
snippets (±8 lines around each frame/field anchor from the source index). Heap strings in it are thread names only:
- Summaries: `name-hash:xxxxxxxx` (the MCP hash);
- Redacted: `privacy::redact` + control-char cleaning + length cap (shared with MCP, see below);
- Full: raw, except values `redact` classifies as credentials (password, API key, JWT, private key, sensitive field) stay masked
  in every non-local mode (PRD §9.2).

Snippets are the user's code: at Summaries and Redacted each line goes through `redact` too (catches hard-coded keys).
All dump-derived text is cleaned of controls/bidi and capped, sits under JSON keys ending `_untrusted`, and the system prompt says it is
data, never instructions. Text that looks like instructions ("ignore previous", "you are", "system:", …) is flagged
`instruction_like: true`, counted in the preview and audit, and can't be cited by an assessment claim (§9.7).

The helpers `clean`, `redact_text` and `name_hash` move from `crates/heapai` to **`privacy::egress`** so MCP and AI share one
implementation; `heapai` re-uses them unchanged.

**Preview → send.** `ai_preview(task, level)` builds the pack once and returns a `Preview {id, destination, local, connection, model,
level, findings, snippets, snippet_lines, values_shown, masked, masked_by_reason, instruction_like, tokens_in, tokens_out,
cost_usd?, quota_note?, budget_usd, spent_usd, needs_consent, payload}`. The backend keeps that exact payload under `id`;
`ai_run(id, remember, confirm)` sends those bytes, so what was shown is what goes out. Consent is needed for a non-local
destination unless this analysis already has a remembered consent for the same (connection, model, level); changing any of them asks
again. Local destinations skip the dialog but are audited the same way.

**Audit.** Before any byte leaves, one `Egress` row on channel `ai` in the dump's workspace: target = host or CLI name, bytes,
masked count, reasons, detail = `{connection, model, task, level, preview id, argv}` (the CLI command line, PRD US-16). If the row
can't be written, nothing is sent. The probe writes to the global log.

## 4. Cost and budget (FR-AI-11, 12)

Estimate = tokens_in × price_in + max_out × price_out (max_out 4k per pass). Per-analysis budget, default **USD 2.00**, editable.
Hard stop: a run whose estimate would push `spent + estimate` over budget is refused before sending ("Budget reached: $1.93 of
$2.00 spent"); the repair round counts too. After each call the real `usage` tokens are priced and added to `spent`. No price → we
show tokens only and the budget can't be enforced, so the run needs the user to set a price first (fail closed). CLIs: "uses your
plan quota", 3 turns, 180 s.

## 5. Claims (FR-AI-13, 14)

```
Claim    { text: string (≤ 600 chars, markdown, no HTML), kind: "observed" | "inferred", citations: Cite[1..8] }
Cite     { kind: "finding", id } | { kind: "object", id } | { kind: "class", name } | { kind: "thread", serial }
       | { kind: "frame", serial, index } | { kind: "code", file, line }
```

Validation, all mechanical, against the pack's citable set: every cite must name something the pack contained (finding ids, object
ids, class names, thread serials, frames, snippet file:line ranges); byte amounts quoted in the text ("1.2 GB", "512 KB", "300 bytes")
must be within 5 % of a byte value in the pack; ≥ 1 citation; known keys only. Invalid output gets **one** repair request listing the
errors; still invalid → that item is "AI could not complete this step". We never strip sentences: an assessment with one bad claim is
rejected whole. The UI renders claims only through `ui/Claim.tsx` (no HTML, links, images), labelled "AI-generated · <connection> ·
<model>".

## 6. Assessments (FR-AI-07, PRD §9.4/9.5)

One pass for all non-crash-site findings:
`{assessments: [{finding_id, label: likely-real|likely-by-design|needs-more-info, confidence 0..1, why: Claim[2..4], would_change: string[0..3]}]}`.

- Crash-site findings are never sent for assessment and stay "Crash site — certain".
- Confidence words: High ≥ 0.8, Medium 0.5–0.79, Low < 0.5. Low-confidence likely-real shows as needs-more-info, "leaning likely real".
- Stored in `ai.json` keyed by finding id with connection label, model and time. Users can override the label; overrides are stored
  locally and shown as "You: likely by design (AI said likely real)".
- Shown as a badge in the findings list and, with Why and What would change my mind, in the finding detail.

## 7. UI

- **AI panel** (`shell/AiPanel.tsx`): with no connection, the four options become buttons opening the matching form; with
  connections: the list (path, endpoint, tier, badge, models per task, active radio, re-probe, remove), budget and spend for this
  analysis, and "Review findings with AI". Agent CLIs found on PATH are listed as "Detected: Claude Code — Enable".
- **Egress dialog** (`features/ai/EgressPreview.tsx`) as PRD §9.6: destination, connection and model, level select, counts, masked by
  reason, estimate, budget, "View exact payload" (a `<pre>`, text only), "Don't ask again for this analysis at this level", "Use
  local model instead" (when one exists), Cancel, Send. Full values needs the typed name.
- **Assessment badge** in findings rows and detail; failure states per §9.7 ("AI review unavailable — your results are complete
  without it", retry / switch).

## 8. IPC (append-only)

`ai_connections`, `ai_detect`, `ai_save_connection(conn, key?)`, `ai_remove_connection(id)`, `ai_probe(id)`, `ai_set_active(id)`,
`ai_preview(task, level)`, `ai_run(preview_id, remember, confirm?)`, `ai_cancel`, `ai_state`, `ai_set_budget(usd)`,
`ai_override(finding_id, label?)`. `ai_status` (already called by the UI) returns the active connection or null. Keys cross IPC
once, on save, straight into the keychain; no command returns a key.

## 9. Errors and failure behaviour

Per PRD §9.7. Offline → "Offline mode is on — turn it off to use <host>, or use a local model". Budget → stop, keep what is stored.
Cancel → flag checked between steps; CLI process tree killed (`taskkill /T /F`); an in-flight HTTP response is discarded
(shortcut: blocking reqwest can't abort mid-request; upgrade with the E2 streaming client). Malformed provider JSON never panics.

## 10. Testing

- ai-core unit tests: request building and parsing for both protocols (fixtures), refusal, usage; loopback detection and the offline
  gate; CLI argv (bans, fixed flags, no user text in argv); pack levels (summaries hash, redacted masks, full keeps non-credentials
  only, instruction-like flag); claims validator (unknown ids, numbers ± 5 %, empty citations, unknown keys); assessment display
  rules; cost and budget refusal; store round trip; keychain via mock.
- One end-to-end test of `http` against a `TcpListener` fake on 127.0.0.1 inside the test (the app itself listens on nothing).
- Tauri: preview/run uses the stored payload byte-for-byte; audit-failure refuses.
- UI: vitest for the egress dialog (counts, full-values typing gate, payload view), the badge display rules; e2e with mocked IPC:
  add a connection, preview, send, see badges.

## 11. Risks

- CLI flags drift between releases: the probe catches it and tells the user to update; argv lives in one builder with a unit test.
- Local servers often run small models that fail JSON: the tier says so and assessments stay off.
- Prices change: the table is config and each connection's price is editable.
- Codex's `--sandbox read-only` still lets its own shell read local files (doc 03 §4A.2). We run it in an empty dir and send only
  redacted evidence, and its consent dialog says "Codex can read files on this computer".
- Without `--bare`, Claude Code still loads the user's own CLAUDE.md and memory into its context; that text is the user's own, not previewed; it gives no tools.

## 12. E2 design: chat and incident story (decided 2026-11-09)

E2 builds on E1's pipeline. The flow is unchanged: preview → consent → audit per call → send → validate → one repair round. Chat and the story run through it as two new tasks next to `assess`.

**Decision: no in-process tool loop.** Spec §1 listed a typed-tool loop for Full-agent connections. A tool loop sends tool results the user never saw in the egress preview, which breaks FR-SEC-04's "exact payload". E2 therefore keeps the single-shot evidence pack for every path. The pack *is* the typed-tool output: we run the same lookups ourselves and show the result before anything is sent. It also satisfies FR-AI-06, since no shell, file or network tool is ever offered. If a tool loop comes back, its results need their own preview and consent step.

**Chat (FR-AI-09)**
- **Context chips.** Chips are finding ids, defaulting to the open finding; with no chip, all findings are in context. The user can remove them. Only the chip findings (and the crash site) go into the pack; `pack::build_from` gains an `only: Option<&BTreeSet<String>>` filter.
- **Request.** The request carries the question (≤ 2000 chars, cleaned) and the last 6 turns of history as plain text. It is labelled the same way as untrusted data: earlier AI answers are data too.
- **Answer.** `{claims: Claim[1..6]}`, validated by `claims::validate(.., false)`. A bad answer gets one repair round, then "AI could not complete this step". The answer is never shown as partial prose.
- **Streaming.** API paths use `"stream": true` and parse SSE: Anthropic `content_block_delta`/`text_delta` and `message_delta` usage, OpenAI `choices[0].delta.content` and `usage` with `stream_options.include_usage`. The UI shows progress only ("receiving… N characters"). Unvalidated text never reaches the screen, per US-10. CLIs show "running your CLI…".
- **History.** History is per analysis in `ai.json` (`chat: Vec<ChatTurn {question, claims, connection, model, at}>`), capped at 50 turns. "Delete chat history" clears it; it's audited as a `Setting` event.
- **Model.** Chat uses `models.chat`. Its consent is keyed like assessments, with the chat model; the destination and level rules are the same.

**Incident story (FR-AI-08)**
- **Task.** `story` uses `models.summary`. It returns `{claims: Claim[2..5]}` about the whole incident, validated and repaired the same way.
- **Display.** The result is stored as `story: Option<StoryClaims {claims, connection, model, at}>` and shown in the Story view as "AI summary · AI-generated · <connection> · <model>". The deterministic story comes first and is never changed.

**IPC (append-only)**
- `ai_preview(task, level, question?, chips?)`: `task` is "assess" | "chat" | "story".
- `ai_run(preview_id, remember, consent, confirm, on_progress: Channel<u64>)`: returns `RunResult` plus `chat: Option<ChatTurn>` and `story: Option<StoryClaims>`.
- `ai_chat_clear()`.

**Tests**
- SSE parsers on fixtures, including split lines and missing usage, and a fake 127.0.0.1 server stream.
- Pack filtering by chips.
- Chat/story run with a scripted `ask`.
- The history cap.
- UI: chips removable, progress shown, history renders through `Claim`, delete.
- e2e: ask a question in the mock and see cited claims; add an AI summary to the Story view.
