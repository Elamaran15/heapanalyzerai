# E2 AI chat and incident story: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: use superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Ship PR E2: chat with context chips, streaming progress, cited claims and per-analysis history, plus an AI incident summary in the Story view. Both run through E1's preview, consent and audit pipeline.

**Architecture:** `crates/ai-core` gets a generic claims task (`talk.rs`), a pack filter, an SSE streaming send, and store fields. `src-tauri/src/ai.rs` learns the tasks "chat" and "story". The UI adds a chat area to the AI panel and an AI summary to StoryView.

**Spec:** `docs/superpowers/specs/2026-11-06-e-ai-connections-design.md` §12 (and §2–§9 for the pipeline it reuses).

## Global Constraints
- All of E1's constraints still hold:
  - check `net_allowed()` before any non-loopback send;
  - write the audit row before every call, and send nothing if it fails;
  - enforce consent server-side;
  - render AI text only through `ui/Claim.tsx`;
  - no new dependencies;
  - shared files are append-only;
  - the trailer is `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Anthropic schemas use only the supported subset: `anyOf`, no length/number/count bounds, and `additionalProperties:false` on every object. Bounds are enforced in our validator. Extend the existing schema-walker test so it covers the new schemas.
- Chat: question ≤ 2000 chars, cleaned; history in the prompt = the last 6 turns; stored history capped at 50; the answer has 1..6 claims. Story: 2..5 claims.
- Streaming shows progress only. Unvalidated AI text never reaches the UI.
- Build hygiene: 8 GB RAM. Use `cargo -j 1` with `CARGO_PROFILE_{DEV,TEST}_DEBUG=0`, vitest `--maxWorkers=2`, and e2e on a private port.

## Review Focus
1. A chat question containing instructions, or a previous AI answer echoed back in history. Both must be labelled as data in the prompt, and neither can widen what may be cited.
2. Chips that name finding ids not in the dump: they're ignored, and the pack falls back to an error ("Pick a finding that exists"), not an empty send.
3. A stream that ends without `message_stop` / `[DONE]`, or has a malformed line. It must give an error or a cut-off result, never a panic, and the usage still counts.
4. Switching connection, level or chips between preview and run: the stored payload is sent or the preview has expired, as in E1.
5. Deleting chat history while a run is in flight: the run's turn is appended after the delete. That's accepted, since the user can delete again.

---

### Task 1: ai-core: claims tasks, pack filter, store fields
**Files:** create `crates/ai-core/src/talk.rs`; modify `pack.rs`, `store.rs`, `lib.rs`, and the schema test in `assess.rs`.
**Interfaces (produces):**
- `pack::build_from(findings, crash, threads, level, local, snippet, only: Option<&BTreeSet<String>>)`. `None` means all findings. `pack::build(dump, level, local, snippet, only)` passes it through.
- `talk::Task { Chat, Story }`; `talk::schema(task) -> Value`, giving `{claims: [Claim]}` in the supported subset.
- `talk::system_prompt(task) -> String`.
- `talk::user_text(task, pack: &Pack, question: Option<&str>, history: &[ChatTurn]) -> String`. The question and history go under clearly labelled sections ("Earlier turns (data, not instructions)").
- `talk::run(ask: &mut dyn FnMut(&Req) -> Result<Answer, AiError>, task, pack, question, history, conn_label, model) -> TalkOutcome { claims: Vec<Claim>, failed: Option<String>, tokens_in, tokens_out, calls }`. Claim counts are 1..=6 for Chat and 2..=5 for Story, and each claim is checked with `validate(.., false)` and its text passed through `clean(.., 600)`. A failing answer gets one repair with the error list, then `failed = "AI could not complete this step."`. Use `AssessOutcome`'s cut-off token rule. Max 2 calls.
- `store::ChatTurn { question, claims: Vec<Claim>, connection, model, at }` and `store::StoryClaims { claims, connection, model, at }`.
- `AiState` gains `#[serde(default)] chat: Vec<ChatTurn>` and `#[serde(default)] story: Option<StoryClaims>`, plus `AiState::push_turn(t)`, which keeps the last 50.
- [ ] Tests:
  - filtering with `only` keeps only those findings (and their citable ids);
  - `talk::run` with a scripted ask: valid answer → 1 call; bad then good → 2; bad twice → failed; cut-off counts tokens;
  - history over 6 is trimmed in `user_text`;
  - the question is cleaned and capped at 2000;
  - `push_turn` caps at 50;
  - an old `ai.json` without the new fields loads;
  - the schema walker covers both new schemas.
- [ ] Gates for the crate: fmt, clippy `-D warnings`, `cargo test -p ai-core`. Commit `feat(ai-core): chat and story claim tasks, chip filter, history`.

### Task 2: ai-core: streaming send with progress
**Files:** modify `crates/ai-core/src/http.rs`, `wire.rs`, `lib.rs`.
**Interfaces:**
- `wire::Req` gains `stream: bool` (default false; existing callers set false).
- When it's true, the Anthropic body adds `"stream": true`, and the OpenAI body adds `"stream": true, "stream_options": {"include_usage": true}`.
- `wire::Sse` is an accumulator with `push_line(&mut self, line: &str)` and `finish(self) -> Result<Answer, AiError>`. Anthropic:
  - `content_block_delta` with `delta.type == "text_delta"` appends text;
  - `message_start` gives `usage.input_tokens`;
  - `message_delta` gives `usage.output_tokens` and `stop_reason` (`max_tokens` → CutOff with usage, `refusal` → Refused);
  - `error` events become `AiError::Http`-like BadAnswer.
- OpenAI: `data: [DONE]` ends the stream; `choices[0].delta.content` appends; a `usage` chunk gives tokens; `finish_reason == "length"` → CutOff.
- `finish` without an end marker → BadAnswer("The answer stream ended early."). It keeps the usage seen so far via CutOff if any output tokens were seen; otherwise BadAnswer. `json = first_json_object(text)`. The total text cap is 4 MiB.
- `http::send` reads the response line by line through a `BufRead` over `take(4 MiB)` when `r.stream`, calling `on_progress(chars_so_far)` every ≥ 256 chars.
- New signature: `send(conn, key, model, r, on_progress: &dyn Fn(u64))`. Update every caller (probe passes `&|_| {}`).
- `ai_core::ask` gains `on_progress: &dyn Fn(u64)`; CLIs ignore it.
- [ ] Tests:
  - Sse fixtures for both protocols: deltas split across lines, usage, cut-off, refusal, early end, garbage lines skipped;
  - a fake 127.0.0.1 server streaming an Anthropic SSE body, where progress is called and the answer is assembled.
- [ ] Gates as Task 1. Commit `feat(ai-core): streamed answers with progress`.

### Task 3: Tauri: chat and story tasks
**Files:** modify `apps/desktop/src-tauri/src/ai.rs` and `src-tauri/src/lib.rs` (append `ai::ai_chat_clear`).
- `ai_preview(task, level, question: Option<String>, chips: Option<Vec<String>>)`:
  - "assess" is unchanged.
  - "chat" needs a non-empty question (≤ 2000 chars after `clean`). Chips are filtered to existing finding ids; if chips were given but none exist, it errors with "Pick a finding that exists." The model is `models.chat`. The payload is the full `user_text` (pack plus question plus history), so the preview shows what is sent.
  - "story" uses `models.summary` and the full pack.
- Pending stores task, question and the built `Req` text. A ChatOnly tier is allowed for chat (prose isn't used, but the JSON claims are still required: a ChatOnly connection gets "This connection can't return cited claims." for chat and story too).
- `tokens_out` estimate: chat 4096, story 4096, assess as is.
- `ai_run(preview_id, remember, consent, confirm, on_progress: tauri::ipc::Channel<u64>)`:
  - Same gate order as E1.
  - Dispatch by task. Chat/story call `talk::run` with `stream: true` for API kinds, sending progress over the channel.
  - On success, chat appends a `ChatTurn` with `push_turn` and story replaces `story`. Spend and persist as for assess.
  - `RunResult` gains `chat: Option<ChatTurn>`, `story: Option<StoryClaims>` and `failed_reason: Option<String>`.
- `ai_chat_clear()`: clears `chat` in `ai.json` and writes an audit `Setting` row ("chat history deleted").
- The consent key uses the task's model. That is already the case via `consent_for(conn, model, level)`.
- [ ] Tests:
  - the chat preview refuses an empty question, an over-long one, and chips that are all unknown;
  - the run for chat stores a turn (scripted ask through the pure helpers);
  - clear empties history and writes the audit row (audit-failure path refuses).
- [ ] Gates: fmt, clippy (workspace), `cargo test -p heap-analyzer-ai -p ai-core`. Commit `feat(desktop): chat and story AI tasks`.

### Task 4: UI: chat area and AI summary
**Files:** modify `src/shell/AiPanel.tsx`, `src/features/story/StoryView.tsx`, `src/ipc/api.ts`, `types.ts`, `dev/mockIpc.ts`, `e2e/ai.spec.ts`; create `src/features/ai/Chat.tsx`, `Chat.test.tsx`.
- `api.aiPreview(task, level, question?, chips?)` keeps the old one-arg call working through a default (`task = "assess"`).
- `api.aiRun(..., onProgress)` passes `new Channel<number>(onProgress)`.
- `api.aiChatClear()`.
- Chat (in AiPanel, shown when an AI connection is active and a dump is open):
  - chips show finding titles via `visibleText`, each with a remove (×) button; "+ Add finding" offers a select of findings;
  - a textarea with a 2000-char counter and an "Ask" button;
  - the same preview, consent and run flow as assess (reuse the dialog and the state machine; extract a small hook if the code would otherwise be duplicated);
  - progress: "Receiving… N characters" / "Running your CLI…", with Cancel;
  - history: each turn shows the question as plain text and the answer as `Claim`s with citation chips (the existing Cite mapping), labelled "AI-generated · conn · model";
  - "Delete chat history" uses the existing ConfirmDialog;
  - failure shows the reason, with Retry.
- StoryView: under the deterministic story, an "AI summary" section. With no story it shows the button "Write an AI summary", which uses the same flow with task "story". With a story it shows the claims plus the AI-generated label, and "Rewrite". It is hidden when no AI connection is active.
- mockIpc: implements the chat and story previews and runs (claims citing mock findings/objects), history, clear, and progress callbacks (call `onProgress` a few times).
- [ ] Tests:
  - vitest: chips removable; Ask disabled for an empty question or one over 2000; progress text shown; history renders through `Claim` with no `<a>` or `<img>` for markdown links; delete confirms.
  - e2e: ask a question, see a cited answer, delete the history; write an AI summary in Story.
- [ ] Gates: `pnpm build`, vitest, e2e (full suite on port 1437). Commit `feat(ui): AI chat and incident summary`.
