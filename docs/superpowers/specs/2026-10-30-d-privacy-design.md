# Sub-project D: privacy — design

**Status:** for founder review. **Date:** 2026-10-30. **Branch:** `claude/feat-d-privacy-f39de2`.
**Authority:** [MVP roadmap](2026-10-30-mvp-completion-roadmap-design.md) §4–5, [PRD v0.2](../../04-PRD.md) §6.15 and FR-CODE-06, [architecture v2](../../03-ARCHITECTURE-TECH-STACK.md) §2.1, §3.3.

## 1. Goal and scope

One redaction engine that every egress path calls, UI masking of sensitive values only, an audit log, an offline switch, workspace location and purge.

| Req | What this spec delivers |
|---|---|
| FR-SEC-01 | `redact(value, ctx)`: field-name rules, secret/PII patterns with checksums, entropy (only with a hint). Called by MCP, `heapai analyze` and, later, AI (E) and reports (F). |
| FR-SEC-02 | Masked values show a category chip and a **Reveal** button. Reveal is per value, per view, audited. Ordinary values stay visible. `mask_all` setting covers "org policy can mask all". |
| FR-SEC-03 | Audit table in each workspace's `meta.sqlite`; every egress, reveal, privacy-setting change and purge writes one row. |
| FR-SEC-05 | Workspace dir under `%LOCALAPPDATA%\HeapAnalyzerAI\workspaces\<sha256>\`, never next to the dump. |
| FR-SEC-07 | Secure delete of an analysis; auto-purge after N days (default 30). |
| FR-SEC-08 | Offline switch, **on by default**, with a status-bar badge; `net_allowed()` guard for every future network path. |
| FR-CODE-06 | Inline values (Locals, Inspector, Peek) use the same masked component. |

**Founder decisions (2026-10-30):** reveal is one value in one view (re-masks on navigation); the audit log is SQLite per workspace; offline mode is on by default; entropy masks only with a supporting hint.

**Out of scope:** egress preview (FR-SEC-04, sub-project E), MCP scopes and per-session approval (G), encryption at rest (FR-SEC-06, Should), a settings page (FR-SET-01/04: settings live in `settings.json` until then), custom redaction rules UI.

## 2. Architecture

New crate **`crates/privacy`**:

```
crates/privacy/
  src/lib.rs        pub use redact::*; #[cfg(feature = "store")] pub mod {audit, settings, workspace, purge}
  src/redact.rs     rules, patterns, checksums, entropy (deps: regex, serde)
  src/audit.rs      meta.sqlite audit table (rusqlite, bundled)
  src/settings.rs   settings.json: offline, purge_days, mask_all
  src/workspace.rs  workspace dir helper (shared with H, §6)
  src/purge.rs      secure delete, auto-purge
  tests/corpus.rs   table-driven redaction corpus
```

- The pure half (`redact`) has no I/O. heap-core depends on `privacy` with `default-features = false`, so the engine does not pull in SQLite.
- The `store` feature (default on) adds `rusqlite` (`bundled`, MIT; SQLite public domain) and `sha2` (MIT/Apache). The desktop app and `heapai` use it.
- `regex` (MIT/Apache) is linear-time, so hostile heap strings cannot trigger catastrophic backtracking.
- Rejected: masking in TypeScript (plaintext would cross IPC; MCP and CLI need it in Rust anyway); redacting only at egress (misses FR-SEC-02/CODE-06).

## 3. Engine API (roadmap §5 contract)

```rust
pub struct Ctx<'a> {
    pub field: Option<&'a str>,   // referring field or variable name
    pub class: Option<&'a str>,   // owner class of that field
    pub mask_all: bool,
}
#[derive(Serialize)] pub struct Redacted { pub text: String, pub masked: bool, pub reasons: Vec<Reason> }
#[derive(Serialize)] #[serde(rename_all = "snake_case")]
pub enum Reason { FieldName, Jwt, ApiKey, PrivateKey, Password, Card, Iban, Ssn, Email, Phone, HighEntropy, Policy }

pub fn redact(value: &str, ctx: &Ctx) -> Redacted;       // pure; masked text = "[redacted: email]"
pub fn audit(ws: &Workspace, event: &AuditEvent) -> Result<(), PrivacyError>;   // store
pub fn net_allowed() -> bool;                             // store; false while offline
```

The names `redact`, `Redacted {text, masked, reasons}` and `audit(event)` are the roadmap contract. Additions (`Ctx`, `Reason`, `net_allowed`) do not change it. Sub-project G adds MCP scopes on top of `redact`; this API stays small so G only adds a scope check before it.

### 3.1 Classification order

The first match wins; all matching reasons are reported.

1. **Policy.** `ctx.mask_all` masks everything (`Policy`).
2. **Field-name rule.** `ctx.field` is split into lowercase words at camelCase, `_`, `-` and `.` boundaries (`apiKey` → `api key`). It is sensitive when it contains a sensitive word or adjacent pair: `password, passwd, pwd, passphrase, secret, token, credential(s), auth, authorization, bearer, ssn, cvv, cvc, iban, pin, otp, cookie, session`, or the pairs `api key, access key, private key, card number, credit card, social security`. Whole words only, so `tokenizer`, `authority`, `authorName` and `pinned` do not match. It is **not** sensitive when the last word is a metadata word: `count, length, size, enabled, type, timeout, ttl, expiry, expires, name, id, url, path, file, header, class, mode`. So `sessionTimeout` and `tokenType` stay visible. Applies to any value, including primitive fields (`int pin`).
3. **Patterns** (anchored or word-bounded, inside the value):
   - JWT: three base64url segments, the first decoding to JSON with `"alg"`.
   - API keys by known prefixes: `AKIA/ASIA` + 16, `ghp_/gho_/ghs_/github_pat_`, `xox[abpr]-`, `sk_live_/rk_live_/sk-` + ≥ 20, `AIza` + 35, `glpat-`.
   - Private keys: `-----BEGIN … PRIVATE KEY-----`.
   - Password in a URL or connection string: `scheme://user:pass@`, `password=`/`pwd=` key-value.
   - Card: 13–19 digits (spaces/dashes allowed) that pass **Luhn** and have a known IIN prefix.
   - IBAN: country code + 2 digits + up to 30 alphanumerics, length per country, **mod-97 = 1**.
   - SSN: `ddd-dd-dddd` with valid area/group/serial (not 000/666/9xx, 00, 0000). Dashed form only.
   - Email: RFC-lite `local@domain.tld`, TLD ≥ 2 letters.
   - Phone: E.164 `+` and 8–15 digits, or a grouped national form with ≥ 10 digits. Bare digit runs do not count.
4. **Entropy with a hint.** A value ≥ 20 characters with no whitespace, base64/hex/base64url charset, Shannon entropy ≥ 3.5 bits/char (hex ≥ 3.0) is masked **only if** a hint is present: a key-ish word in `ctx.field` or `ctx.class` (`key, secret, token, credential, signature, hmac, salt, nonce`), or an in-value prefix (`Bearer `, `Basic `, `key=`, `token=`, `secret=`). UUIDs, hashes, ids and base64 blobs in ordinary fields stay visible.

Masked `text` is `[redacted: <first reason>]`; it never contains any part of the original value.

## 4. Wiring into today's code

- **`ValuePreview`** (heap-core `threads.rs`, `ipc/types.ts`) gains `reasons: Reason[]`. `masked: true` means "classified sensitive and masked"; `masked: false` now means **"checked and not sensitive"**. When masked, `text` is the masked text and `truncated` is false.
- **`FieldValue`** (`inspect.rs`) gains `masked: bool`, `reasons` and `preview: Option<ValuePreview>`. Primitive fields are redacted by field name (`display` replaced when masked). A field referring to a `java.lang.String` gets that String's preview, redacted with `Ctx { field, class }`, so Inspector and Peek show `password → [redacted]` inline.
- **Remembered field classification.** When `object_fields` masks a String because of its field name, heap-core records that String's id in `HeapDump::sensitive_ids` (a `Mutex<HashSet<u64>>`, appended to `lib.rs`). `object_summaries` masks those ids with reason `field_name` too, so opening the String from the field, the palette or a hex jump keeps it masked. No UI plumbing and no `via` parameter are needed.
- **`shortcut:`** a String never seen through a sensitive field (opened directly by id before its owner was inspected) is redacted by pattern only. Upgrade once A's inbound references land: classify a String by any referring field. Egress paths always pass their own context, so this limit applies to the screen only.
- Locals have no names in HPROF and `LocalsTable` shows no values today, so it is unchanged. Peek shows the local's fields, which carry field-name context.
- **`reveal_value(id, field: Option<String>)`** — new Tauri command. With no field it returns the String `id`'s text; with a field it returns that field's value of object `id` (a primitive's display, or the referred String's text). Capped like previews. It writes an audit row `{kind: reveal, target: "0x<id>[.field]", reasons}` first; if the audit write fails, nothing is returned.
- **MCP** (`heapai/src/mcp.rs`): `name_untrusted` and `summary_untrusted` go through `redact` after `clean`. Each tool call writes `{kind: egress, channel: mcp, tool, bytes, masked_count}`. G later adds scopes and session ids to the same row.
- **`heapai analyze`** (`report.rs`): thread names and summaries are redacted. Output is audited as `channel: export`.
- Raising `masked` everywhere is checked by a test: every `ValuePreview` constructor goes through one function, `preview(text, ctx)`, in heap-core.

## 5. UI

- **`ui/Masked.tsx`.** Given a `ValuePreview` or `FieldValue`: when not masked, renders `visibleText(text)` as today. When masked, renders a chip "*Email* · hidden" and a **Reveal** button (`aria-label="Reveal <field> (email), this is logged"`). On click it calls `api.revealValue`. The plaintext is held in component state only and shown through `visibleText`. Navigating away unmounts it, so the value re-masks (decision: one value, one view).
- It is used in `features/inspector/ObjectInspector` (object preview and field values) and `features/code/PeekZone` (field values).
- **Offline badge.** `ui/OfflineBadge.tsx`, rendered by `shell/StatusBar.tsx` next to "Nothing has left this computer": "Offline" / "Online". Clicking it opens a confirm dialog. Turning offline mode off says what that allows ("git sources and AI connections may use the network"). The change is audited. Commands: `privacy_status() -> {offline, purge_days, mask_all}`, `set_offline(bool)`.
- **Secure delete.** A palette command "Delete this analysis securely…" with a confirm dialog that says, in plain words, that on SSDs deletion is best effort. Command: `delete_analysis()`.
- Mock IPC (`dev/mockIpc.ts`) gets the new commands, appended.

## 6. Workspace, settings and audit storage

- **Workspace helper (shared with H).** H has no spec yet, and D needs the location in wave 1. D therefore ships the tiny helper and H consumes and extends it (reuse, manifest, index files):
  - `privacy::workspace::root() -> PathBuf` = `%LOCALAPPDATA%\HeapAnalyzerAI\` (`$XDG_DATA_HOME`/`~/.local/share` elsewhere).
  - `Workspace::for_dump(path) -> Result<Workspace>`: streams the dump through SHA-256 once, then opens or creates `root()/workspaces/<sha256>/`. Callers cache it per opened dump.
  - The directory is never derived from the dump's own folder; a test asserts this.
  - **ACLs:** the directory inherits `%LOCALAPPDATA%`'s per-user ACL (user, SYSTEM, Administrators). No extra ACL crate at MVP.
  - The agreement is recorded in the shared session notes; if H changes the name, D adapts.
- **Settings:** `root()/settings.json` with `{ "offline": true, "purge_days": 30, "mask_all": false }`. A missing or unreadable file means the defaults. A corrupt file is never silently replaced: it falls back to offline and is reported.
- **Audit:** `meta.sqlite` in the workspace, one table:
  ```sql
  CREATE TABLE IF NOT EXISTS audit(
    ts TEXT NOT NULL, kind TEXT NOT NULL,      -- egress | reveal | setting | purge
    channel TEXT, target TEXT, bytes INTEGER, masked_count INTEGER, reasons TEXT, detail TEXT);
  ```
  Rows never contain heap values; `target` is an object id, tool name or file name. Append-only from our code. **If the audit write fails, the egress is refused.** Setting changes and purges are written to the current workspace if one is open, and always to `root()/audit-global.sqlite`, so a purge that deletes a workspace's own log still leaves a record.

## 7. Offline mode

- `net_allowed()` reads the setting (cached, refreshed on `set_offline`).
- **Contract for H and E:** every outbound network call checks `net_allowed()` first and fails with "Offline mode is on" otherwise. Today there is no network code, so no caller exists yet. H (git over HTTPS) and E (AI) must add it, and their reviews check for it.

## 8. Purge and secure delete

- **Secure delete:** for every file in the workspace, overwrite it once with zeros, `sync_all`, then remove the tree. The UI states that SSDs and copy-on-write file systems may keep old blocks.
- **Auto-purge:** at app start, delete workspaces whose last open (the `meta.sqlite` mtime) is older than `purge_days`. It also removes stale `heapai-retention-*` scratch dirs from A in the temp folder. Each purge is audited in `audit-global.sqlite`.
- Errors never panic. Purge is skipped for the currently open workspace.

## 9. Error handling

- `PrivacyError` (`thiserror`) covers I/O, SQLite and settings. `redact` itself is infallible and never panics; tests include invalid UTF-8-lossy text, 1 MB strings and control characters.
- Egress that cannot be audited fails closed; the UI shows the reason through `ErrorState`.

## 10. Testing

- **Redaction corpus** (`crates/privacy/tests/corpus.rs`): ≥ 150 table rows `(value, field, class, masked, reason)`.
  - **Must mask:** fake JWTs; AWS, GitHub, Slack, Stripe, Google, GitLab-shaped keys; PEM headers; `postgres://u:p@h`; Luhn-valid Visa/MC/Amex; valid IBANs (DE, GB, FR, NL); SSNs; emails; E.164 and grouped phones; `password` field with `hunter2`; `int pin` = 1234; high-entropy value in a `apiSecret` field; `Bearer <random>`.
  - **Must stay visible:** UUIDs; SHA-1/256 hex in a `hash` field; class names; Windows and Unix paths; URLs without credentials; version strings; ISO timestamps; Luhn-failing 16-digit numbers; order numbers; `000-12-3456`; bare 10-digit numbers; base64 of short words; English sentences; `tokenizer`, `authorName`, `pinned` fields; `sessionTimeout = 30`.
- heap-core tests (synthetic dumps): a `password` String field is masked in `object_fields` and then in `object_summaries` for that String's id; an ordinary String preview has `masked: false, reasons: []`.
- `privacy` store tests: audit rows written, a failing audit refuses reveal, offline default, corrupt settings fall back to offline, secure delete removes the tree, auto-purge respects `purge_days` and skips the open workspace, workspace dir is never under the dump's folder.
- MCP test: a thread named with an email comes out `[redacted: email]`.
- Vitest: `Masked` renders plaintext only after reveal, re-masks on remount. E2E with axe: reveal flow, offline badge toggle, secure-delete confirm.

## 11. Changes to shared files and contracts

- **Contract:** shape unchanged; additions `Ctx`, `Reason`, `net_allowed()`, `ValuePreview.reasons`, `FieldValue.{masked, reasons, preview}`, `HeapDump::reveal`, `reveal_value`.
- **Outside the roadmap's D ownership** (minimal, flagged in the PR): the offline badge in `shell/StatusBar.tsx`; `heapai` `mcp.rs` and `report.rs` (egress paths, required by the contract); the workspace helper (agreed with H, §6).
- Appended only: root `Cargo.toml` members and deps, `src-tauri/src/lib.rs` `generate_handler!`, `ipc/api.ts`, `ipc/types.ts`, `dev/mockIpc.ts`.
- New deps: `regex`, `rusqlite` (`bundled`), `sha2`; all MIT/Apache, checked by `cargo deny check`.
