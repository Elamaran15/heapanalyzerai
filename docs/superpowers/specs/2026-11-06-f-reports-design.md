# F: reports and exports — design

**Date:** 2026-11-06. **Covers:** FR-RPT-01, 02, 03, 04, 09, 10 and FR-NC-06 (roadmap row F). **Depends on:** B (`HeapDump::findings()`), C (findings UI), D (`privacy::redact`, `privacy::audit`).
Decisions were taken from the roadmap and PRD under the parent session's delegation; the founder reviews them in the PR.

## Shape
- **Rust renders, the UI only chooses.** The text is built in Rust from engine data, so dump strings never travel UI → file unchecked. The UI sends `{format, preset}` and nothing else.
- New crate **`crates/report`** (deps: `heap-core`, `privacy` without `store`, `serde`). It is pure: `render(dump, &Options) -> Rendered {text, masked_count, reasons}`. No I/O, so the CLI can reuse it later (FR-CLI-01, not in F).
- Two Tauri commands (appended): `export_preview(format, preset) -> Rendered` and `export_save(format, preset) -> Option<String>` (the saved file name, `None` if the user cancelled).
- **Save dialog only (FR-RPT-09):** `export_save` opens the native dialog **from Rust** (`tauri_plugin_dialog` `blocking_save_file`). The webview never supplies a path and gets no `dialog:allow-save` permission, so there is no other way to write.
- **Egress order (D's contract):** render (which redacts) → the user previewed it → dialog → `audit(ws, Egress, Export)` → write. If the audit fails, nothing is written and the user sees the error. If the write fails after the audit, the error is shown; the audit row still records the attempt.

## Formats
`Format` = `html | github | ado | linear | jira | csv`.
- **HTML (FR-RPT-01):** one self-contained file, `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">`, one inline `<style>`, no scripts, no links to remote resources, no images. Every dump-derived string goes through `esc()` (`& < > " '`). We never pass raw HTML in, so escaping at generation replaces DOMPurify (no new npm dependency). The UI preview uses a `sandbox=""` iframe with `srcdoc`.
- **Markdown/ticket (FR-RPT-02):** GitHub and Azure DevOps use the same GFM renderer (tables). Linear uses GFM without tables (bullet lists). Jira uses wiki markup (`h2.`, `||head||`, `*bold*`). Dump strings are escaped per flavour: in GFM every ASCII punctuation character gets a backslash, which also stops inline HTML, links and images. In Jira the wiki specials (`* _ - + ^ ~ ? [ ] { } | ! # @ \`) and `:` (so `scheme://` cannot autolink) get a backslash. Control characters become spaces; bidi, zero-width and other hidden characters are shown as `\uXXXX` in every format.
- **Values CSV (FR-RPT-03):** one row per field of every object cited by a finding (deduplicated, at most 200 objects × 200 fields), plus one row for a cited `String` itself. Columns: `finding,object,class,field,type,value,masked,reasons`. Values use the same redaction as the inspector: field rule, patterns, and the dump's mask-all policy. RFC 4180 quoting on every cell. **Formula injection:** a cell starting with `= + - @ \t \r` gets a leading `'`, unless the whole cell is a number.

## Presets (FR-RPT-04, FR-NC-06)
| | Internal | Customer-safe | Executive summary |
|---|---|---|---|
| Dump location | full path | file omitted | omitted |
| Crash thread | redacted name + serial | serial only | omitted |
| Titles | plain + technical | plain + technical | plain only |
| Evidence | all citations | all citations | omitted |
| Fix | summary, steps, before/after | same | summary only |
| Findings | all | all | top 5 |
| Unfinished detectors | listed | listed | count only |
| Values CSV strings | redaction rules | **all values masked** (policy) | all values masked |

Customer-safe follows J4/J8: secrets and personal data masked, no local paths.

## Reproducibility (FR-RPT-10)
Every format starts with (CSV: `#` comment lines): engine version (`heap-core` crate version), detector version (new `heap_core::DETECTOR_VERSION`, bumped when a rule changes its output), size model (name, header, array header, ref size, align), HPROF format, captured-at time, and the preset. No generation timestamp, so the preview is byte-identical to the saved file.

## Redaction and counting
Dump-derived text (class, field and method names, crash reason, thread name) passes `privacy::redact(text, Ctx{mask_all: dump policy})` before escaping. `masked_count` and the union of reasons are returned with the preview and written to the audit row (`target` = `<format>/<preset>`, `bytes` = file size, `detail` = the file name only, never the full path).

## UI
- **Export…** button in the Findings view header opens `ExportDialog` (`src/features/reports/`), built on the existing dialog pattern (`ui/ConfirmDialog`).
- Controls: format radio group (HTML, GitHub, Azure DevOps, Linear, Jira, Values CSV) and preset radio group. Below them: "N values masked (reasons)" and the preview (sandboxed iframe for HTML, `<pre>` for text). **Save…** calls `export_save`. On success: "Saved <name>". Cancel closes. Errors use `role="alert"`.
- Shared files get appended lines only: `ipc/api.ts`, `ipc/types.ts`, `dev/mockIpc.ts`, `src-tauri/src/lib.rs`, root `Cargo.toml`.

## Errors
No dump open → "No heap dump is open." Retention or detector failures already appear in `FindingReport.runs` and are reported like the list does. Every engine call is bounds-checked; the renderer never panics on hostile strings (test with control characters, `<script>`, `=cmd|`, very long names).

## Tests
- `report` crate unit tests on an in-memory dump (heap-core's test builder) and on hand-made `FindingReport`s: escaping per format (`<script>`, `onerror`, `](http://x)`, `![x](http://x)`, `|`, newlines), CSP meta present, no `<script`/`http` in HTML output, CSV formula prefixes and number exemption, presets (no path in customer-safe, executive top 5 and no evidence), reproducibility header, masked count.
- Tauri: `export_target` / audit-row helper unit test; failure to audit means no write (tested on the helper that takes a writer closure).
- vitest: ExportDialog renders the preview, switches format and preset, shows the masked count, Save calls the API.
- e2e (mock): open Findings → Export → switch to Jira, see the preview, Save → "Saved …"; axe on the dialog in both themes.

## Not in F
PDF and SARIF (GA), branding, direct ticket creation, CLI `--format`, AI sections (E adds them, labelled "AI-generated"), a generation timestamp, a separate Reports activity.
