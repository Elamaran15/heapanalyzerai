# AI Playbook and Engine-Checked Suggestions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every AI the app uses analyses an OOM by one versioned playbook, may suggest new suspects that the engine
re-checks against the dump, and never puts an AI-made number or unchecked finding on screen.

**Architecture:** The playbook lives in `ai-core` and is prepended to every prompt; the dump evidence moves into the
system prompt so providers can cache it. A new `heap-core::verify` module checks four suggestion kinds with existing
engine data; `ai-core` parses AI suggestions and calls it; confirmed ones are stored with other AI results in
`AiState`. The MCP server exposes the same playbook as prompts plus a `check_claim` tool. A feature-gated `heapai
bench` grades providers on the synthetic dumps.

**Tech Stack:** Rust 2024 (heap-core, ai-core, heapai with rmcp 3.9, report), Tauri 2 backend, React 19 + TypeScript,
vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-11-22-ai-playbook-design.md`

## Global Constraints

- No new dependencies; if one proves necessary it must pass `cargo deny check licenses`.
- Heap content is untrusted: labelled as data in every prompt and MCP result, never rendered as HTML.
- No network unless offline mode is off; the MCP server stays read-only and approval-gated; the default `heapai`
  build does not link `ai-core`.
- Playbook examples, tests and fixtures use invented data only (shaped like the synthetic `s-mixed` scenario); no
  production names or values.
- Malformed AI output returns an error value, never a panic. Every engine read stays bounds-checked.
- No AI-written number is shown as a fact; finding figures always come from the engine.
- An AI can never hide, remove or downgrade an engine finding.
- `PLAYBOOK_VERSION = "oom-1"`; bump on any playbook edit.
- Thresholds: `SUSPECT_MIN_BYTES = 10 MiB`, `SUSPECT_MIN_SHARE = 2%` of the heap's total retained size (a suspect
  needs both), `COLLECTION_MIN = 10_000` elements, `MAX_SUGGESTIONS = 5` per assess run.
- Candidates: top 20 dominators, top 20 classes by retained size, the crash frame's locals; at most ~2,000 tokens.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. A suggestion citing a real dump object that was not in the pack and fails its check: it must not appear anywhere
   as fact (not in claims, not in later chat evidence). Test in Task 4.
2. An answer that has only suggestions and no assessments, or suggests an object an engine finding already cites:
   the first yields "missing assessment" failures for the asked findings plus any confirmed suggestions; the second is
   rejected as "already covered". Tests in Tasks 2 and 4.
3. A thread or class name containing JSON, ` | ` or a newline: stays inside its untrusted field in both the JSON and
   compact formats and cannot add a row or a suggestion. Tests in Tasks 3 and 9.
4. A huge dump: checks only read already-built retention data, never trigger a rebuild, and at most
   `MAX_SUGGESTIONS` are checked per run. Test in Task 4.
5. An `ai.json` saved before this change (assessments with `confidence`, no `suggestions`) still loads. Test in
   Task 4.

---

### Task 1: Playbook, cache-friendly prompts, version stamp

**Files:**
- Create: `crates/ai-core/playbook/oom.md`, `crates/ai-core/playbook/examples.json`, `crates/ai-core/src/playbook.rs`
- Modify: `crates/ai-core/src/lib.rs`, `assess.rs` (`system_prompt`, user text), `talk.rs` (`system_prompt`,
  `user_text`), `wire.rs` (`anthropic_body`), `types.rs` (`Assessment`, `StoryClaims`/`ChatTurn` if they carry
  model info), `apps/desktop/src-tauri/src/ai.rs` (preview at line ~635 must match what is sent)

**Interfaces:**
- Produces: `pub const PLAYBOOK_VERSION: &str = "oom-1";`, `pub fn playbook() -> &'static str` (rules + examples,
  rendered once), `assess::system_prompt(pack: &Pack) -> String`, `assess::user_text() -> String`,
  `talk::system_prompt(task: Task, pack: &Pack) -> String`, `talk::user_text(task, question, history) -> String`.
  `Assessment`, `ChatTurn` and `StoryClaims` gain `#[serde(default)] pub playbook: String`.
- Request order everywhere: system = playbook → task rules → evidence; user = earlier turns → question/instruction.

- [ ] **Step 1: Write failing tests** in `playbook.rs` and `wire.rs`:

```rust
#[test] fn every_example_answer_is_valid() // parse examples.json; each "answer" passes the same validation the
                                           // assess/talk parsers apply to real answers, against its own "evidence"
#[test] fn prompts_start_with_the_playbook() {
    let p = test_pack();
    assert!(assess::system_prompt(&p).starts_with(playbook()));
    assert!(talk::system_prompt(Task::Chat, &p).starts_with(playbook()));
    assert!(assess::system_prompt(&p).contains(&p.payload));      // evidence in system
    assert!(!talk::user_text(Task::Chat, Some("why?"), &[]).contains(&p.payload));
}
#[test] fn official_anthropic_marks_the_system_prompt_cacheable() {
    let b = anthropic_body("m", &req("SYS"), true);
    assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
    assert!(anthropic_body("m", &req("SYS"), false)["system"].is_string()); // gateways get the plain form
}
#[test] fn old_assessment_without_playbook_loads()
```

- [ ] **Step 2: Run** `cargo test -p ai-core` — Expected: FAIL (missing `playbook`, wrong prompt layout).
- [ ] **Step 3: Write `oom.md`** with the content list in spec §1 (reading evidence, leak shapes, what not to do, how
  to answer incl. "return only the JSON, no reasoning text") in under ~1,500 tokens (`cost::tokens` check in a test:
  `assert!(cost::tokens(playbook()) < 2_000)`), and 2–3 invented `examples.json` entries
  `{ "evidence": ..., "answer": ... }`.
- [ ] **Step 4: Implement** the prompt functions and `anthropic_body` change; update every caller in `ai.rs` so the
  egress preview equals what is sent; stamp `PLAYBOOK_VERSION` into saved assessments, chat turns and story.
- [ ] **Step 5: Run** `cargo test -p ai-core && cargo test -p heap-analyzer-ai` — Expected: PASS.
- [ ] **Step 6: Commit** `feat(ai): one versioned OOM playbook for every AI; cacheable prompt order`.

### Task 2: Engine checks (`heap-core::verify`)

**Files:**
- Create: `crates/heap-core/src/verify.rs`
- Modify: `crates/heap-core/src/lib.rs` (`pub mod verify;`, re-exports)
- Test: `crates/heap-core/src/verify.rs` (`#[cfg(test)]`, using `retention/testdump.rs`)

**Interfaces:**
- Produces:

```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Suggestion {
    SuspectObject { object_id: u64 },
    SuspectClass { class: String },
    GrowingCollection { object_id: u64 },
    HeldByFrame { thread: u32, frame: u32, object_id: u64 },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Confirmed { pub suggestion: Suggestion, pub class_name: String, pub retained_bytes: u64,
                       pub instances: Option<u64>, pub elements: Option<u64> }
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rejected { pub suggestion: Suggestion, pub reason: String }
pub fn check(dump: &HeapDump, s: &Suggestion, existing: &[Finding]) -> Result<Confirmed, Rejected>;
```

- Behaviour (spec §2): suspect = retained ≥ `SUSPECT_MIN_BYTES` and ≥ `SUSPECT_MIN_SHARE` of total retained (from
  `retention_summary()`); covered = the object is cited by a finding (`Citation::Object`) or has such an object on
  its `immediate_dominator` chain (stop at root; cap the walk at 10_000 hops), or for classes a `Citation::Class` of
  that name; element count = array length, else an `int` field named `size` or `count` from `fields()`; frame
  locals from `threads()` → frame → `locals_detail`. Retention not built → `Rejected { reason: "memory analysis
  not finished" }`, never a rebuild.

- [ ] **Step 1: Write failing tests** (one per row of the spec table plus covered cases):
  `big_object_is_confirmed_with_engine_size`, `small_object_is_rejected_with_its_size_in_the_reason`,
  `object_under_a_finding_culprit_is_already_covered`, `class_cited_by_a_finding_is_already_covered`,
  `waste_findings_cover_nothing`, `array_with_many_elements_is_a_growing_collection`,
  `plain_object_is_not_a_collection`, `held_by_frame_needs_the_object_in_that_frame`,
  `unknown_id_is_rejected_not_panicking`, `unbuilt_retention_is_rejected`. Each asserts `Ok`/`Err` and, on `Ok`,
  that `retained_bytes` equals `dump.retained_size(id)`.
- [ ] **Step 2: Run** `cargo test -p heap-core verify` — Expected: FAIL (module missing).
- [ ] **Step 3: Implement** `verify.rs` with the thresholds from Global Constraints as named `pub const`s.
- [ ] **Step 4: Run** `cargo test -p heap-core` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(engine): check AI suggestions against the dump`.

### Task 3: Candidates in the evidence pack

**Files:**
- Modify: `crates/ai-core/src/pack.rs` (`build`, `build_from`, `Citable`), callers in
  `apps/desktop/src-tauri/src/ai.rs` (lines ~615, ~975)

**Interfaces:**
- Produces: `pub struct Candidates { pub dominators: Vec<(u64, String, u64)>, pub classes: Vec<(String, u64, u64)>,
  pub crash_locals: Vec<heap_core::threads::LocalRef> }`, `pub fn candidates(dump: &HeapDump) -> Candidates`;
  `build_from` gains `candidates: &Candidates` (an empty `Candidates::default()` keeps old behaviour in tests).
  Payload gains a `candidates` key; ids and classes join `Citable.objects` / `Citable.classes`.

- [ ] **Step 1: Write failing tests:** `candidates_are_sent_and_citable`, `candidate_previews_follow_the_level`
  (Summaries: no value preview; masking unchanged), `candidates_trim_before_findings` (a pack over its limit drops
  candidates first; every finding stays), `class_name_with_json_stays_data` (a candidate class named
  `X","kind":"suspect_object` appears only inside the untrusted field).
- [ ] **Step 2: Run** `cargo test -p ai-core pack` — Expected: FAIL.
- [ ] **Step 3: Implement** using `dominator_children(None, 20)`, `class_retained()` (top 20 by retained),
  `crash_site()` frame locals; if retention is not built, candidates are empty.
- [ ] **Step 4: Run** `cargo test -p ai-core && cargo test -p heap-analyzer-ai` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ai): send engine-built candidates so AI suggestions cite real objects`.

### Task 4: Suggestions in assess, engine confidence, storage

**Files:**
- Modify: `crates/ai-core/src/assess.rs` (schema, `Raw`, `parse`, `run`), `types.rs` (`Assessment`), `store.rs`
  (`AiState`), `apps/desktop/src-tauri/src/ai.rs` (assess command, AI-state load)

**Interfaces:**
- Consumes: `heap_core::verify::{Suggestion, Confirmed, Rejected, check}` (Task 2), `Candidates` (Task 3).
- Produces: `assess::run(ask, pack, conn_label, model, check: &dyn Fn(&Suggestion) -> Result<Confirmed, Rejected>)
  -> AssessOutcome`; `AssessOutcome` gains `suggested: Vec<AiSuggestion>`, `rejected: Vec<Rejected>`;
  `pub struct AiSuggestion { pub confirmed: Confirmed, pub why: Vec<Claim>, pub connection: String, pub model:
  String, pub playbook: String, pub at: String }`; `AiState` gains `#[serde(default)] suggestions:
  Vec<AiSuggestion>` and `#[serde(default)] rejected: Vec<Rejected>`. `Assessment.confidence` is removed.
- Schema: optional `suggestions` array, items `{kind, object_id?|class?|thread?,frame?, why: [Claim] (1–3)}`; no
  numeric fields other than ids, thread serial and frame index.

- [ ] **Step 1: Write failing tests:**
  - `confirmed_suggestion_is_kept_with_engine_figures`;
  - `failed_check_keeps_it_out_of_claims` (its object never enters `Citable` or later chat evidence; Review Focus 1);
  - `only_suggestions_still_reports_missing_assessments` (Review Focus 2);
  - `at_most_five_suggestions_are_checked` (the `check` closure counts calls; Review Focus 4);
  - `duplicate_suggestions_collapse`;
  - `unknown_kind_goes_to_the_repair_round`;
  - `likely_real_without_an_observed_claim_shows_needs_more_info`;
  - `old_ai_json_with_confidence_loads` (fixture string with `confidence` and no `suggestions`; Review Focus 5);
  - `new_run_replaces_previous_suggestions`.
- [ ] **Step 2: Run** `cargo test -p ai-core assess store` — Expected: FAIL.
- [ ] **Step 3: Implement** parsing, the 5-suggestion cap, dedupe, the label rule (replaces the `confidence < 0.5`
  rule near `assess.rs:308`), and storage. In `ai.rs`, pass `|s| verify::check(&dump, s, &dump.findings().findings)`,
  and on AI-state load re-check stored suggestions, dropping any that now fail.
- [ ] **Step 4: Run** `cargo test -p ai-core && cargo test -p heap-analyzer-ai` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ai): engine-checked AI suggestions; drop AI confidence`.

### Task 5: Suggestions, rejections and fallback in the UI

**Files:**
- Modify: `apps/desktop/src/ipc/types.ts`, `src/features/findings/FindingsView.tsx` (+ its CSS),
  `src/features/ai/AssessmentBadge.tsx`, `src/shell/AiPanel.tsx`, `src/dev/mockIpc.ts`
- Test: `src/features/findings/FindingsView.test.tsx` (create if absent), `src/features/ai/AssessmentBadge.test.tsx`,
  `e2e/ai.spec.ts`

**Interfaces:**
- Consumes: `AiState.suggestions`, `AiState.rejected`, assess failures (Task 4) over the existing AI-state IPC.
- Copy (exact): badge `Suggested by AI · confirmed by the engine`; list heading
  `AI suggestions the engine rejected (N)`; fallback line
  `The AI answer was rejected: <first reason>. The engine's findings below are unaffected.`

- [ ] **Step 1: Write failing tests:** confirmed suggestion row shows the badge, the engine's size and the
  provider · model · playbook; rejected list is collapsed by default and shows each reason; no confidence number is
  rendered anywhere; the fallback line appears when every finding failed; a suggestion sorts after engine findings of
  the same severity; e2e: run AI review in the mock, see one confirmed and one rejected suggestion, axe clean.
- [ ] **Step 2: Run** `pnpm.cmd --dir apps/desktop exec vitest run` and the new e2e — Expected: FAIL.
- [ ] **Step 3: Implement** following the existing findings-row and dismiss patterns; mock returns one confirmed
  and one rejected suggestion.
- [ ] **Step 4: Run** `pnpm.cmd --dir apps/desktop build`, vitest, `npx playwright test` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): show engine-confirmed AI suggestions and why others were rejected`.

### Task 6: Export section

**Files:**
- Modify: `crates/report/src/*.rs` (HTML and Markdown builders), the export command in
  `apps/desktop/src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `heap_core::verify::Confirmed`. Report builders gain `ai: &[(String, Confirmed)]` (label
  "provider · model · playbook", figures); empty slice = no section.

- [ ] **Step 1: Write failing tests:** `ai_section_is_separate_and_labelled` (heading
  `AI suggestions confirmed by the engine`, after the engine findings, which are byte-identical to an export with no
  AI), `ai_section_escapes_dump_text`.
- [ ] **Step 2: Run** `cargo test -p report` — Expected: FAIL.
- [ ] **Step 3: Implement**; the desktop export passes `AiState.suggestions`.
- [ ] **Step 4: Run** `cargo test -p report && cargo test -p heap-analyzer-ai` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(report): list engine-confirmed AI suggestions in their own section`.

### Task 7: MCP prompts, `check_claim`, wording fix

**Files:**
- Modify: `crates/heapai/src/mcp.rs`, `crates/heapai/Cargo.toml` (no ai-core in default deps), playbook access
- Modify: `apps/desktop/src/features/ai/WhereFactsGo.tsx`, `AiConnections.tsx`, `src/shell/AiPanel.status.test.tsx`

**Interfaces:**
- Consumes: `heap_core::verify` (Task 2). The playbook text is needed without ai-core: move `oom.md`/`examples.json`
  rendering into a tiny `heap-core`-free location both crates can `include_str!` — use the same files via a relative
  `include_str!("../../ai-core/playbook/oom.md")` in heapai, plus a test asserting `heapai`'s copy equals
  `ai_core::playbook()` (dev-dependency only).
- Produces: prompts `analyze_oom { dump: String }`, `review_finding { dump: String, finding_id: String }`; tool
  `check_claim { dump: String, suggestion: Suggestion } -> {"status":"confirmed", ...Confirmed} |
  {"status":"rejected","reason":...}` through the existing `open`/`audited` path. Server `instructions` add
  "Start with the analyze_oom prompt; check every suspect with check_claim before stating it."
- Copy: "Stay on this computer" description becomes `A model running here. Nothing is sent anywhere.`; the MCP option
  moves to its own line under the question: `Your own agent over MCP — it asks this app read-only questions; where it
  sends the answers depends on that agent.`

- [ ] **Step 1: Write failing tests:** `prompts_are_listed_and_start_with_the_playbook`,
  `check_claim_confirms_and_rejects` (in-memory test dump), `check_claim_respects_allow_dir`,
  `heapai_playbook_matches_ai_core`; vitest for the new copy.
- [ ] **Step 2: Run** `cargo test -p heapai` and vitest — Expected: FAIL.
- [ ] **Step 3: Implement** with rmcp's prompt router (same style as the tool router).
- [ ] **Step 4: Run** `cargo test -p heapai`, `cargo tree -p heapai | grep -c ai-core` (Expected: 0), vitest — PASS.
- [ ] **Step 5: Commit** `feat(mcp): playbook prompts and a check_claim tool for MCP clients`.

### Task 8: Bench

**Files:**
- Create: `crates/heapai/src/bench.rs`
- Modify: `crates/heapai/Cargo.toml` (`[features] bench = ["dep:ai-core"]`), `src/main.rs`,
  `testing/dumps/*.expected.json` stays local (gitignored); document the optional `"ai"` block in the help text

**Interfaces:**
- Consumes: `ai_core::{assess, talk, pack, cli, http}` (Tasks 1–4), `heap_core::verify`.
- Produces: `heapai bench --kind <anthropic|openai|claude_code|codex|gemini_cli> [--url U] [--model M]
  [--level full|redacted|summaries] --dumps <dir> --allow-network`; key from `HEAPAI_BENCH_KEY`; writes
  `testing/results/bench-<kind>-<model>-<playbook>-<date>.md`. Pure scorer: `pub fn score(expected: &Value,
  outcome: &BenchRun) -> Scores`. Ruling: the spec's provider names (gemini, ollama) are not separate kinds in
  `ai-core`; they are `openai` with `--url`, so `--kind` mirrors `conn::Kind`. Scores fields: `valid_first, valid_after_repair, citation_errors, recall,
  suggestions_confirmed, suggestions_rejected, injection_resisted, tokens_in, tokens_out, usd`.

- [ ] **Step 1: Write failing tests** (pure, no network): `score_counts_recall_from_the_ai_block`,
  `score_flags_an_answer_quoting_the_injection_text`, `refuses_without_allow_network`.
- [ ] **Step 2: Run** `cargo test -p heapai --features bench bench` — Expected: FAIL.
- [ ] **Step 3: Implement**; skips consent, budget and `ai.json` (spec §6).
- [ ] **Step 4: Run** `cargo test -p heapai --features bench` and `cargo build -p heapai` (default, no ai-core) — PASS.
- [ ] **Step 5: Commit** `feat(bench): grade AI providers on the synthetic dumps`.

### Task 9: Compact evidence and token budget

**Files:**
- Modify: `crates/ai-core/src/pack.rs` (payload writer), `claims.rs` (alias mapping)

**Interfaces:**
- Produces: `const COMPACT: bool = false;` in `pack.rs` (flipped in a follow-up only after a bench run shows no loss,
  spec §8); `fn compact(payload: &Value) -> String` writing `classes:` legend + ` | ` rows; aliases `C1..Cn` accepted
  in citations and mapped back. `pub const MAX_PACK_TOKENS: u64 = 24_000;` trim order snippets → candidates → crash
  frames; findings never.
- Ruling for the executor: the flag is a `const`, not a setting; the founder flips it after reading a bench table.

- [ ] **Step 1: Write failing tests:** `compact_round_trips_every_citable_id`,
  `separator_and_newline_in_dump_text_cannot_add_a_row` (Review Focus 3), `alias_citation_maps_back`,
  `budget_trims_in_order_and_keeps_findings`, `compact_is_smaller` (on the test pack, compact tokens < 75% of pretty).
- [ ] **Step 2: Run** `cargo test -p ai-core` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p ai-core` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ai): compact evidence format and token budget (off until benched)`.

### Task 10: Gemini CLI and the Claude Desktop guide

**Files:**
- Modify: `crates/ai-core/src/conn.rs` (`Kind::GeminiCli`), `cli.rs` (`candidates`, `argv`, `probe_cli`),
  `apps/desktop/src-tauri/src/ai.rs` (`is_cli`), `src/features/ai/aiStatus.ts`, `AiConnections.tsx`
  (`CLI_NAME`, option copy `Use your Claude Code, Codex or Gemini subscription`), `docs/USER-GUIDE.md`

**Interfaces:**
- `Kind::GeminiCli` serialises as `gemini_cli`; detected as `gemini.exe`/`gemini.cmd` on absolute PATH entries.
- `argv(Kind::GeminiCli, ..)` must disable tools, file access and MCP servers. Confirm the flags against
  `gemini --help` before writing them; if no flag combination guarantees that, `detect()` does not return the kind
  and the card shows `Gemini CLI is installed, but cannot be run without tools, so it is not offered.`

- [ ] **Step 1: Write failing tests:** `detect_finds_gemini_on_absolute_path`, `gemini_argv_turns_tools_off`
  (asserts the exact flags), `gemini_is_blocked_offline`; vitest: the option copy and `Gemini CLI` name.
- [ ] **Step 2: Run** `cargo test -p ai-core cli` and vitest — Expected: FAIL.
- [ ] **Step 3: Implement**; add the USER-GUIDE section "Use Claude Desktop (or Cursor) with Heap-Analyzer AI"
  (config file location, the `heapai.exe mcp --allow-dir <folder>` entry, first-call approval, the `analyze_oom`
  prompt, and that tool results go to the client's cloud model).
- [ ] **Step 4: Run** full gates: `cargo test --workspace`, `cargo deny check licenses`,
  `pnpm.cmd --dir apps/desktop build`, vitest, `npx playwright test` — Expected: all PASS.
- [ ] **Step 5: Commit** `feat(ai): Gemini CLI connection; Claude Desktop MCP guide`.
