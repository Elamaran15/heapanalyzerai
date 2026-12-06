# Heap-Analyzer AI — guide for Claude Code

Local-first Java heap-dump analyser: our own Rust engine, Tauri 2 + React/Monaco desktop app, a CLI, and a
read-only MCP server. Authoritative design: `docs/03-ARCHITECTURE-TECH-STACK.md` (v2) and `docs/04-PRD.md` (v0.2).

## Hard rules
- **Never use, port or open-for-reference anything under `tools/`, `testing/fixes/` or `testing/work/`.**
  They are private local folders, gitignored, and must stay out of the product. No company names, incident
  details or real data from any private source anywhere in code, tests or docs.
- **Own engine (P1).** `crates/heap-core` is written from the public HPROF format and published algorithms. Other
  analysers (MAT, HeapLens, Shark) may only be *run* as test oracles, never copied.
- **Permissive licences only (P3).** New Rust deps must pass `cargo deny check licenses` (`deny.toml`); new npm deps
  must be MIT/Apache/BSD/ISC; font packages (`@fontsource*`) may also be OFL-1.1. No runtime CDNs.
- **The app opens no network port by default.** UI ↔ core via Tauri IPC commands only.
- **Heap content is untrusted data.** Never render it as HTML; label it when passing it to an AI or MCP client.
- Never commit `*.hprof` or anything from `testing/dumps/`.

## Layout
- `crates/heap-core` — HPROF parser, object index, size model, histogram, fields/strings, threads, crash site.
- `crates/heapai` — `heapai analyze <dump>` and `heapai mcp --allow-dir <dir>` (rmcp, stdio).
- `apps/desktop` — Tauri 2 shell (`src-tauri/`) + React/Vite/Tailwind/Monaco UI (`src/`).
- `docs/` — planning docs and ADRs (`docs/adr/`).
- `testing/` — test strategy artefacts; `testing/dumps/` holds local synthetic dumps (gitignored).

## Commands (Windows; Rust is in `~/.cargo/bin`)
```bash
cargo test -p heap-core                      # engine tests (builds HPROF files in memory)
cargo build --release -p heapai              # CLI + MCP server
target/release/heapai analyze testing/dumps/xs-download-oom.hprof
cd apps/desktop && pnpm build                # type-check + bundle the UI
cd apps/desktop && pnpm tauri dev            # run the desktop app
cd apps/desktop && pnpm tauri build          # NSIS installer
cd apps/desktop && pnpm tauri build --no-bundle   # just the exe, UI embedded
```
Never build the desktop app with plain `cargo build --release`: without the Tauri CLI the exe loads the UI from
`localhost:1420` (the dev server) and shows "can't reach this page". A build-time guard rejects that build.

```bash
cargo deny check licenses                    # licence gate (needs cargo-deny)
```

## Conventions
- Rust 2024 edition, workspace dependencies in the root `Cargo.toml`.
- Every engine read is bounds-checked; malformed dumps return `HeapError`, never panic.
- Comments explain *why*; keep them short. Match surrounding style.
