# G: MCP session approval, scopes and audit — design

**Date:** 2026-11-06. **Covers:** FR-MCP-02, FR-MCP-03, FR-MCP-05 (roadmap row G). **Depends on:** D (privacy), B (findings).

## Flow
1. An agent spawns `heapai mcp --allow-dir <dir>` over stdio. Each process is one **session** with a random id.
2. On the session's first tool call, `heapai` connects to the app's per-user named pipe
   `\\.\pipe\heapai-mcp-<user>` and sends one JSON line:
   `{"session", "client", "client_version", "pid"}`. `client` is the name the agent declared in MCP `initialize`.
3. The app shows a modal: *"<client> (self-declared, can be spoofed) wants to read your heap analyses"* with
   **Deny** (focused), **Allow summaries**, **Allow redacted values**. No answer in 120 s = deny.
4. The app writes `{"scope": "summaries" | "redacted" | null}` and closes the pipe. The decision is audited globally.
5. `heapai` keeps the decision for the life of the process. Approval is bound to the session, never remembered by
   client name. A denial is also final for the session. If the app is not running, the call is refused with
   "open Heap-Analyzer AI and retry", and the next call asks again.

## Scopes (FR-MCP-03)
| Scope | Gets |
|---|---|
| `summaries` (the default choice) | Summary, histogram, crash site, threads, findings. Thread names, which are heap strings, are replaced by `name-hash:<8 hex>`. |
| `redacted` | As above, but thread names are sent through D's `redact` (controls stripped, length-capped, secrets masked), in `_untrusted` fields. |

Full values are never sent over MCP. That needs an org policy, which is not in the MVP.

## Tools
Existing: `analyze_dump`, `get_histogram`, `get_crash_site`, `get_threads`. New: `list_findings` (id, detector,
severity, plain title, retained bytes) and `get_finding` (the full finding with evidence and fix guidance). Finding
titles and citations hold class, field and method names from the dump, so they are cleaned and labelled untrusted.

## Audit (FR-MCP-05)
Every call writes one row before anything leaves: in the dump's workspace when a dump was opened, otherwise in the
global log (refusals, path errors). `detail` is JSON `{session, client, scope, args}`. If the audit write fails,
nothing is sent. A new `AuditKind::Approval` records each decision.

## Security notes
- The pipe is created with `first_pipe_instance(true)` and `reject_remote_clients(true)`. The default DACL lets only
  the owner, admins and SYSTEM write, so another user cannot send a hello.
- Known limit: a process of another local user that creates the pipe name first could auto-approve. `heapai` does
  not yet check the pipe server's owner. Impact: the user's own agent gets data without a prompt. Nothing reaches
  the squatter except the declared client name.
- Windows only. On other platforms `heapai mcp` refuses every call, because there is no app to approve the session.
- The engine still runs inside `heapai`, not as a proxy to the app (shortcut: re-parses the dump; proxy once the
  app keeps analyses open for MCP).
