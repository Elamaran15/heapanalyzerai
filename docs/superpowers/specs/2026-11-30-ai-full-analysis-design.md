# AI full analysis and Markdown report — design

## Intent
Once an AI is connected, the first thing a user wants is one button that analyses the whole dump and tells them,
per issue, **where** it happens, **why**, the **code flow** through the threads and their code, and **how to fix it**,
checked against the engine so it can be trusted. The result is read in the app and downloaded as a standard `.md`.

## Goals
- First AI button: **Analyse the whole dump**. "Review findings with AI" stays, as the second, smaller action.
- One written method (the playbook) that every provider follows, so Claude Code, Codex, Anthropic, OpenAI-compatible
  and local models all give the same shaped answer.
- Every statement in the answer is a claim the engine checks mechanically (citations exist in the evidence, no
  invented sizes), exactly like assessments and the story. Anything that fails gets one repair round, then is dropped.
- A report view inside the app and a **Download .md** that writes the same content in a fixed template.

## Non-goals
- No AI-written Markdown or HTML: the AI returns JSON; our code writes the Markdown. Heap text is never rendered as HTML.
- No new egress path: it reuses the existing preview → consent → audited send → budget flow.
- No change to engine findings: the AI can explain and order them, never add or remove engine findings.

## Approaches
1. **New task in the existing talk pipeline (chosen).** Add `Task::Analysis` next to Chat and Story; a new
   `ai_core::analysis` module owns the schema, prompt, parsing/validation, repair and Markdown. The app's
   preview/run/audit/budget code already handles talk tasks, so the change there is a few match arms.
2. *Separate command pair* (`ai_analysis_preview/run`): duplicates the consent, audit and budget logic — rejected.
3. *Stitch the report from assessments + story*: no where/why/flow/fix per issue, which is the point — rejected.

## The method (playbook "Full analysis", version `oom-3`)
Added to `crates/ai-core/playbook/oom.md`, so it ships with every request:
1. Start from the crash site if there is one: which thread asked for memory last and what its frames hold.
2. Take findings by retained size; for each, find the holder (static field, collection, ThreadLocal, frame local).
3. Follow the reference path from the GC root to the holder; name the thread and frames that fill it.
4. Read the cited code lines: the line that adds to the holder, and whether anything ever removes from it.
5. Decide: real leak, bounded-but-large, or by design. Never call bounded growth a leak.
6. Fix: name the file and line to change and the change (bound, evict, remove listener, stream instead of buffer).
7. Order issues by impact (retained size, crash involvement); at most 5.

## Answer shape (JSON, checked)
```
{ "summary": [Claim 1–3],
  "issues": [ { "title": str (≤120), "finding_id": str|null, "severity": "critical|high|medium|low",
               "where": [Claim 1–3], "why": [Claim 1–4], "flow": [Claim 1–6], "fix": [Claim 1–4] } 1–5 ] }
```
- Claims use the existing claim shape and `claims::validate`.
- `finding_id`, when given, must be a finding in the evidence.
- `where` must cite a code line, frame, field-holding class or object.
- `fix` must cite a code line or class.
- Titles are cleaned like claim text. A missing or invalid issue triggers the one repair round.

## Stored result
`AiState.analysis: Option<AiAnalysis>`. It holds:
- summary and issues;
- the cited code lines, copied from the pack's snippets at run time, so the report shows the code without re-reading sources;
- connection, model, playbook and time.

A new run replaces the old result.

## Report (in-app and `.md`)
Same template both places:
```
# Heap analysis — <dump file name>
_AI analysis by <connection · model>, playbook oom-3, <time>. Every claim was checked against the dump by the engine._
## Summary
## Issue 1: <title>  (severity, engine finding <id> or "AI-identified")
### Where it occurs     (claims + cited code excerpt with line numbers)
### Why it occurs
### Code flow           (numbered: thread #serial → frame → holder)
### How to fix
## Evidence legend
```
- **Escaping:** every untrusted string is GFM-escaped. Class and file names go in code spans with backticks removed. Code excerpts sit in a fence longer than any backtick run inside them.
- **In the app:** the report is React elements, not Markdown converted to HTML.
- **Thread names are left out.** Threads are cited by serial, as elsewhere in the app.

## Download
- `ai_analysis_save` opens the native save dialog with the name `heap-ai-analysis.md`.
- It is audited as an export, with the audit row written first, the same way as `export_save`.

## UI
- AI panel: **Analyse the whole dump** is the primary button and runs the existing egress dialog with task `analysis`.
- On success, the panel shows "AI report ready" with **Open report** and **Download .md**.
- The report opens in a dialog, `AiReport.tsx`. It has a Download button and links from each cited code line to the Code tab.

## Builder's calls (mine)
- Model: the connection's assessment model. Max output tokens: 16,000.
- Cap of 5 issues, matching the suggestion cap.
- The dev mock returns a canned analysis, so e2e runs without a provider.
