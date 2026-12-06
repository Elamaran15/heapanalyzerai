# Contributing to Heap-Analyzer AI

Thanks for helping. Bug reports, ideas, docs fixes and pull requests are all welcome.

## Reporting a bug

Open an issue with what you did, what you expected, and what happened, plus your OS and the app version. If a
dump triggers it, **do not attach the dump**: real dumps contain private data. Describe its shape (size, JVM version,
compressed or not), or reproduce it with a synthetic dump from `testing/harness/synth_hprof.py`.

Security problems go through [SECURITY.md](SECURITY.md), not public issues.

## Getting set up

Follow [Build from source](README.md#build-from-source). The [developer guide](docs/DEVELOPER-GUIDE.md) explains
debugging, the mock UI (`pnpm dev`) and the test suites.

## Making a change

1. Fork the repo and create a branch from `main`.
2. Keep the change focused; one pull request per problem.
3. Add or update tests. Engine tests build HPROF data in memory, so no dump files are needed.
4. Make sure these pass:

   ```bash
   cargo fmt --all --check
   cargo clippy -p <crate you changed> --all-targets -- -D warnings
   cargo test --workspace
   cd apps/desktop && pnpm build && pnpm test
   ```

5. Open a pull request describing what changed and why.

## Project rules

These keep the project safe to use and safe to redistribute:

- **Never commit heap dumps** (`*.hprof`, `*.hprof.gz`, `*.phd`) or any real application data. CI rejects them.
- **Own engine.** `crates/heap-core` is written from the public HPROF format and published algorithms. Other
  analysers (Eclipse MAT, etc.) may be run to compare results, never copied.
- **Permissive licences only.** New Rust dependencies must pass `cargo deny check licenses` (see `deny.toml`); new npm
  dependencies must be MIT, Apache-2.0, BSD or ISC. No runtime CDNs.
- **No network port.** The UI talks to the engine through Tauri IPC commands only.
- **Heap content is untrusted.** Never render it as HTML; label it when passing it to an AI or MCP client.
- **No panics on bad input.** Every engine read is bounds-checked; malformed dumps return `HeapError`.

## License

By contributing, you agree that your contributions are dual licensed under MIT OR Apache-2.0, as described in the
[README](README.md#license).
