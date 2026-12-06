# Security policy

Heap-Analyzer AI reads heap dumps, which can contain passwords, tokens and personal data, so we take security
reports seriously.

## Reporting a vulnerability

**Please do not open a public issue.** Report it privately through GitHub:
[Report a vulnerability](https://github.com/Elamaran15/heapanalyzerai/security/advisories/new).

Include what you found, the steps or a small file that shows it, and the version or commit you tested. Never attach
a real heap dump; build a small synthetic one instead (see `testing/harness/synth_hprof.py`).

You can expect a first reply within 7 days. Once a fix is released we will credit you in the advisory, unless you
prefer not to be named.

## Supported versions

Only the latest release gets security fixes.

## What is in scope

- The `heap-core` parser and the other engine crates reading untrusted dumps, archives and source files
- The desktop app's IPC commands, webview and local file handling
- The `heapai` CLI and its MCP server (path allow-list, session approval, output cleaning)
- The AI integration: egress preview, masking, consent, and handling of AI or provider responses
- The release and CI workflows in `.github/`

A hostile dump that makes the app crash or use too much memory on your own machine is still worth reporting.
