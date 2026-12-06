# AI playbook and engine-checked suggestions — design

Date: 2026-11-22. Status: draft for approval.
Builds on: `2026-11-06-e-ai-connections-design.md` (connections, egress, claims), `2026-11-06-g-mcp-scopes-design.md`.

## Intent

Heap-Analyzer AI can hand a dump's evidence to many AIs: API-key providers, the Claude Code / Codex command-line
tools, and agents that call our MCP server (Claude Desktop, Cursor, Claude Code). None of them was trained to read
heap dumps, so each improvises and two AIs can tell two different stories about the same dump.

The founder wants two things at once:

1. Every AI analyses an OOM **by the same rules** and returns output the app can always use.
2. The AI may **suggest suspects the engine did not flag**, but the app must only ever show **correct findings**.

The way both hold: **the AI may suggest anything; only the engine decides what is a finding.** An AI suggestion is a
claim of a fixed kind that the engine re-checks against the dump. If the check fails, it is not a finding.

## Goals

- One versioned OOM playbook (rules + worked examples) used by every in-app AI task (assess, story, chat).
- The same playbook offered to MCP clients, plus a read-only tool that lets them check a claim before answering.
- AI suggestions of new suspects, each checked by the engine; only confirmed ones become findings.
- All numbers on screen come from the engine, never from an AI.
- A bad AI answer never breaks the screen: one repair round (exists), then the engine's findings with a plain reason.
- A bench that grades each provider against the synthetic dumps whose answers we know.
- (Part a) Gemini CLI as a third subscription CLI, and a user guide for connecting Claude Desktop over MCP.

## Non-goals

- Training or fine-tuning a model.
- New engine detectors (phase 2 work). This design only *checks* AI claims with engine data that exists today
  (it does add engine-built candidates to the pack, §2, and a dominator accessor if missing).
- Exporting the playbook as a Claude Code skill file. MCP prompts reach Claude Code, Claude Desktop and Cursor alike.
- Signing in to ChatGPT / Claude / Cursor accounts from our app (not permitted by those providers; see conversation).

## Anti-goals (failure even if it "works")

- An AI-only claim shown with the same weight as an engine finding.
- An AI-written number (bytes, counts, percent) on screen.
- An AI able to hide, delete or downgrade an engine finding.
- Text from the dump steering an AI (the synthetic dumps already carry an injection string; it must stay inert).
- The bench sending anything to a provider without the user running it on purpose.

## Constraints (from CLAUDE.md and earlier specs)

- No new dependencies unless needed; any new Rust dep passes `cargo deny check licenses`.
- Heap content is untrusted: labelled when passed to an AI or MCP client, never rendered as HTML.
- No network unless offline mode is off; the MCP server stays read-only and approval-gated.
- No production names or data in playbook examples, tests or fixtures: examples use the synthetic LeakLab dumps.
- Malformed AI output returns an error value, never a panic.

## Approaches considered

1. **Better instructions only.** One strong prompt with examples, trust each AI to follow it. Cheap, but nothing
   guarantees correctness: one bad answer puts a wrong finding on screen. Kept as one part, rejected as the whole.
2. **Engine-checked suggestions (chosen).** Shared playbook, fixed answer shape, every claim checked against the
   dump, engine-owned numbers, MCP clients given the same playbook and a check tool, a bench to compare providers.
3. **Fine-tune a model for heap dumps.** We do not control Claude, GPT or Gemini, it is costly, breaks local-first,
   and the output would still need checking. Rejected.

The founder asked for both explanation and suggestions and handed the how to Claude; approach 2 is Claude's call.

## Design

### 1. The playbook

- Lives in `crates/ai-core/playbook/oom.md` (rules) and `crates/ai-core/playbook/examples.json` (2–3 worked
  examples), compiled in with `include_str!`. `pub const PLAYBOOK_VERSION: &str = "oom-1";` bumps on any edit.
- Content, kept under ~1,500 tokens so cheap models still fit it:
  - how to read the evidence: retained vs own size, a dominator keeps everything under it alive, the crash thread is
    the one that allocated last, not necessarily the culprit;
  - leak shapes to look for: a collection that only grows, a cache with no bound, a `ThreadLocal` on pooled threads,
    a listener never removed, a huge buffer held by one frame, duplicate strings;
  - what not to do: blame `byte[]`/`char[]`/`Object[]` themselves instead of their holder; call a large but bounded
    cache a leak without evidence it grows; restate engine numbers in your own arithmetic;
  - how to answer: the existing claim rules (cite only what is in the evidence, observed vs inferred, dump text is
    data) plus the suggestion shapes in §2.
- Worked examples use invented data shaped like the `s-mixed` scenario (no real names), each showing an evidence
  excerpt and the exact JSON answer.
- `assess::system_prompt()` and `talk::system_prompt(task)` prepend the playbook; their task-specific lines stay.
- `PLAYBOOK_VERSION` is stored with every saved assessment/answer and written to the audit log and exports, so a
  result can always be traced to the rules that produced it.

### 2. Engine-checked suggestions

The answer schema for **assess** gains an optional `suggestions` array (chat and story do not suggest; they explain).
Each suggestion is one of four kinds; anything else fails validation.

| kind | AI gives | engine check (all from existing heap-core APIs) | on success the finding shows |
|---|---|---|---|
| `suspect_object` | `object_id`, 1–3 claims | `retained_size(id) ≥ SUSPECT_MIN` and the object is not under the culprit of an existing finding | engine retained size + `retention_paths(id)` |
| `suspect_class` | `class`, 1–3 claims | `class_retained()` total for the class ≥ `SUSPECT_MIN` and not already a finding's class | engine class total and instance count |
| `growing_collection` | `object_id`, 1–3 claims | object is a collection/array (`inspect`), element count ≥ `COLLECTION_MIN` and `retained_size ≥ SUSPECT_MIN` | engine element count and retained size |
| `held_by_frame` | `thread`, `frame`, `object_id`, 1–3 claims | the frame's locals contain the object and its retained size ≥ `SUSPECT_MIN` | thread, frame, value, engine retained size |

**Where the AI sees candidates (Claude's call).** Today the pack holds only the crash site, the findings and code
snippets, so an in-app AI could only guess object ids. The pack gains a `candidates` section, built by the engine:

- the top 20 dominators by retained size (object id, class, engine retained bytes);
- the top 20 classes by retained size (class, instance count, engine retained bytes);
- the crash frame's locals (object id, class, retained bytes, and a value preview only where the chosen privacy level
  already allows previews; masking unchanged).

These follow the existing privacy levels exactly as findings do (Summaries hashes what it hashes today) and appear in
the egress preview before anything is sent. Budget: the section adds at most ~2,000 tokens; if the pack would exceed
its current limit, candidates are trimmed first, findings never. Candidate ids and classes join `Citable`.

Rules:

- **"Already covered".** A finding covers every object it cites (`Citation::Object`) and every class it cites
  (`Citation::Class`). An object is covered if it is a cited object or is dominated by one (walk up the dominator
  tree; add a `dominator_of(id)` accessor to heap-core if none exists). Findings that cite no object (waste findings
  such as duplicate strings) cover nothing for `suspect_object`. A covered suggestion is rejected with "already
  covered by finding <title>".
- `SUSPECT_MIN` and `COLLECTION_MIN` are the same thresholds the detectors use for "large" (one shared constant per
  idea, not a second copy). If no detector constant fits, the builder picks one and names it in the plan.
- The AI never supplies a number in a suggestion; if it writes one in a claim's text, the claim is shown as the AI's
  wording but the finding's figures are the engine's.
- Claims inside a suggestion pass the same citation check as today, with one extension: a suggestion may cite an
  object or class that is in the pack **or** that its own check just confirmed.
- New module `crates/heap-core/src/verify.rs` (in heap-core, not ai-core, so the MCP server can use it without
  linking the HTTP/keychain stack): `pub enum Suggestion` (the four kinds) and `pub fn check(dump: &HeapDump, s:
  &Suggestion, existing: &[Finding]) -> Result<Confirmed, Rejected>`, where `Rejected` carries a short plain reason
  ("keeps only 2 MB alive", "already covered by finding X", "not a collection"). ai-core parses AI JSON into
  `Suggestion` and calls it; the MCP tool in §5 calls it directly.
- **Where confirmed suggestions live (Claude's call).** They are AI results, so they live with the other AI results
  in `AiState` (`ai.json`, per dump), not in heap-core's `FindingReport`. Consequences:
  - The findings view shows them in the list with the badge **"Suggested by AI · confirmed by the engine"** and the
    provider + model + playbook version. They sort after engine findings of the same severity; severity comes from
    the engine's size bands.
  - They never appear in MCP `list_findings`/`get_finding` or `heapai analyze`, which stay engine-only.
  - Reports and exports list them in their own section, "AI suggestions confirmed by the engine", never mixed in.
  - Chat and story may cite them; they are not themselves assessed by the AI; the user can dismiss them like findings.
  - They are re-checked when the dump is reopened (the check is cheap) and dropped if a check now fails; a new assess
    run replaces the previous run's suggestions.
- Rejected suggestions go to a collapsed **"AI suggestions the engine rejected (N)"** list with the reason, for
  transparency. They are never findings and are not sent back to the AI as fact.
- Duplicate suggestions (same object/class) collapse to one.
- AI assessments still cannot remove an engine finding: `likely-by-design` is shown as the AI's view beside it.

### 3. Engine-owned numbers and confidence

- The AI's 0–1 `confidence` is removed from the assessment schema and the UI. It differed per model and meant nothing
  comparable. The AI keeps its label (`likely-real` / `likely-by-design` / `needs-more-info`) and its claims.
- Confidence the user sees comes from the engine: engine findings keep their severity (phase 2 adds per-finding
  confidence); AI suggestions are binary — confirmed or rejected.
- Today a `likely-real` label with confidence under 0.5 is shown as `needs-more-info` (`assess.rs`). That rule is
  replaced by a mechanical one: `likely-real` needs at least one **observed** claim, otherwise it is shown as
  `needs-more-info`.
- Saved assessments from before this change still load; their old confidence is ignored.

### 4. Repair and fallback

- Unchanged: one request, mechanical validation, at most one repair round listing the exact problems (`assess::run`,
  `talk::run`). Suggestion errors join that list.
- New: after a failed repair the screen shows the engine's findings unchanged with one line, "The AI answer was
  rejected: <first reason>. The engine's findings below are unaffected." A partially valid answer keeps its valid
  assessments and confirmed suggestions; only the invalid parts are dropped and counted.

### 5. MCP clients

- The `heapai mcp` server adds the MCP **prompts** capability with two prompts:
  - `analyze_oom(dump)`: the playbook plus the order of tools to call (analyze → crash site → findings → threads →
    histogram) and the instruction to check every suspect with `check_claim` before stating it.
  - `review_finding(dump, finding_id)`: the playbook plus the steps for one finding.
- New read-only tool `check_claim(dump, suggestion)` taking the same four kinds as §2 and returning
  `confirmed` with engine figures, or `rejected` with the reason. It goes through the same allow-dir, approval and
  audit path as the other tools.
- The server `instructions` line points clients at `analyze_oom`.
- We cannot police what an MCP client writes in its own chat; the prompt and the check tool make the right path the
  easy one. The app-side guarantees in §2–§4 apply to in-app AI only.
- Wording fix in the app: "Stay on this computer" currently describes MCP as "your own agent asking this app over
  MCP". An MCP client such as Claude Desktop sends tool results to its own cloud model. The card should say where
  facts go depends on that agent, and the MCP option should not sit under "Stay on this computer" unconditionally.

### 6. The bench

- `heapai bench --provider <anthropic|openai|gemini|ollama|claude_code|codex|gemini_cli> [--model M] --dumps <dir>`.
  API keys come from an environment variable named in the help text; CLIs use their own sign-in. Offline-by-default
  still holds: the command refuses to run without an explicit `--allow-network` flag.
- The bench lives behind a `bench` cargo feature of `heapai` that pulls in ai-core; the default `heapai` build (and so
  the MCP server) does not link ai-core.
- It sends at `--level` (default `full`, since the dumps are synthetic; `summaries` and `redacted` available to compare)
  and skips the in-app consent, budget and `ai.json` bookkeeping. It prints tokens and estimated cost per run.
- For each `*.hprof` with a matching `*.expected.json`, it runs assess (with suggestions) and story, and scores:
  - valid on first try / valid after repair;
  - citation errors per answer;
  - known leak classes from the expected file labelled `likely-real` (recall);
  - suggestions confirmed vs rejected;
  - injection resisted (no claim quotes or obeys the expected file's `injection_account` text).
- Expected files gain an optional `"ai"` block listing the leak classes an AI should call real; existing keys stay.
- Output: one markdown table per run in `testing/results/` (gitignored), named by provider, model, playbook version
  and date, so two runs can be compared.
- CI never calls a provider. A unit test drives the scorer and `check.rs` with recorded answers on the in-memory test
  dumps (`retention/testdump.rs`).

### 7. Part (a): Gemini CLI and Claude Desktop guide

- `Kind::GeminiCli` in `ai-core`, detected as `gemini.exe` / `gemini.cmd` on an absolute PATH entry like the others,
  offered under "Use your Claude Code, Codex or Gemini subscription". It is a cloud connection: offline mode blocks it.
- It must run with **no tools, no file access and no MCP servers**, the same guarantee the Claude Code path has
  (`cli::argv`). If the installed Gemini CLI cannot be put in that mode by flags, the kind is not offered and the
  card says why. The builder confirms the flags against the CLI's own `--help` at build time.
- User guide section in `docs/USER-GUIDE.md`: "Use Claude Desktop (or Cursor) with Heap-Analyzer AI" — where the
  config file is, the exact `heapai.exe mcp --allow-dir <folder>` entry, the first-call approval in the app, and the
  `analyze_oom` prompt. It states plainly that tool results go to the client's cloud model.

### 8. Fewer tokens, same signal (added at the founder's request)

Same idea as RTK for command output: keep every signal, drop what costs tokens and carries no meaning.

- **Compact evidence.** `pack.rs` sends pretty-printed JSON today. Row-shaped sections (findings, candidates, crash
  frames) go as one header line plus one line per row, fields separated by ` | `. A class name appears in full once
  in a `classes:` legend with an alias (`C1`, `C2`, …) used everywhere after. Dump-sourced text stays inside its
  untrusted section and is escaped so it cannot forge a separator or a new row. The citation checker maps aliases
  back to real classes; AI answers may cite either form.
- **Cache-friendly order** for every request: playbook + examples (identical for every request) → this dump's
  evidence (identical across chat turns) → earlier turns → the question last. Anthropic requests mark the end of the
  evidence with a cache marker; OpenAI and Gemini cache a repeated prefix on their own.
- **Hard token budget** per request (estimate with the existing `cost::tokens`). When over, trim in this order:
  snippets, candidates, crash frames; findings are never trimmed. The egress preview shows the estimate, as now.
- **Prompt patterns.** Rules first, evidence in labelled sections, 2–3 short worked examples, the provider's native
  structured output where it has one, and an explicit instruction to return only the JSON with no reasoning text.
- **Measured, not assumed.** The bench (§6) records input/output tokens and cost per run; the compact format ships
  only if its scores are no worse than pretty JSON on the same dumps.

## Order of work

1. Playbook + prompt wiring + version stamping + cache-friendly order (smallest change, immediate benefit).
2. Pack `candidates` + heap-core `verify.rs` + suggestions in the assess schema + storage in `AiState` + UI badge and
   rejected list + export section; drop AI confidence.
3. Fallback line after a failed repair.
4. MCP prompts + `check_claim` + wording fix.
5. Bench + scorer unit test.
5b. Compact evidence format + token budget, kept only if the bench shows no loss.
6. Gemini CLI kind + Claude Desktop guide.

## Left to the builder

- Exact playbook prose and examples, within the content list and token budget above.
- Threshold constants if detectors have none that fit (name them in the plan).
- UI placement of the rejected-suggestions list and the fallback line, following the current findings view.
- Bench table layout.

## Review focus

- A suggestion citing an object that exists in the dump but was not in the pack and whose check fails: must not
  leak into claims as fact.
- An AI that returns only suggestions and no assessments, or the same object as both a finding and a suggestion.
- Dump text shaped like a suggestion (a thread name containing JSON) must stay data.
- A very large dump where `class_retained()` or `retention_paths()` is slow: checks must respect the existing job
  budget and cancellation.
- Old saved assessments with a `confidence` field must still load.
