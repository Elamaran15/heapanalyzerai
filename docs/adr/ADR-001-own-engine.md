# ADR-001: We build our own heap engine

- Status: Accepted (2026-10-27)
- Context: docs/03-ARCHITECTURE-TECH-STACK.md §1 (P1, P4, P6).

## Decision
`crates/heap-core` is our own Rust implementation of HPROF parsing, indexing, sizing and (next) dominators,
written from the public HPROF format and published algorithms. Eclipse MAT, HeapLens and Shark are used only as
external test oracles. Nothing from the old prototype (`tools/`) is used.

## Consequences
- Full ownership and a clean provenance story for customers and investors.
- More engineering work up front; mitigated by the week-14 contingency gate (doc 03 v2 §9).
