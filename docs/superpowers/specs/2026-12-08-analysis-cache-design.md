# Analysis cache next to the dump — design

Date: 2026-12-08. Status: draft for approval.

## Why

Opening the same heap dump again takes as long as the first time. On a 7.9 GB laptop the 3.6 GB
statement-export dump takes about 28 minutes every time:

| Stage | Time |
|---|---|
| Checking | 4 min |
| Reading | 4 min |
| Indexing | 7 min |
| What each object keeps alive | 13 min |

People reopen a dump to look again, to show someone, or to continue next day. A dump that hasn't
changed should open in seconds.

## Goals

- Reopening an unchanged dump shows the incident story (crash site, findings, threads, top memory)
  within a few seconds.
- A changed or replaced dump is detected, analysed fresh, and its cache rewritten.
- A broken, partial, foreign or outdated cache file never breaks opening: the app ignores it and
  analyses fresh.
- Step 2: every view, including object inspection, GC-root paths and values, is instant on reopen too.

## Non-goals

- The CLI (`heapai analyze`) and the MCP server don't use the cache in this work. They can adopt it later.
- No cache sharing between machines beyond copying the folder alongside the dump. It works only if the
  copy keeps the size and content.
- The "count objects twice" waste is a separate fix. Checking and Reading each scan the whole dump only
  to count objects; counting once saves about 4 min on every first open. It's tracked as a follow-up.

## Anti-goals (this would be a failure even if it works)

- Showing results from a different or changed dump as if they were current.
- A cache that makes the first open noticeably slower, or that fails the open when it can't be written.
- Writing anything next to the dump that holds more than the analysis needs (no copies of the heap's
  string values beyond what the findings and threads already show).

## Constraints

- **Decision (user, 2026-12-08):** the cache lives next to the dump. This overrides NFR-SEC-11
  ("dump folder unchanged", PRD §S11) for this one sidecar, which the user accepted knowingly. If the
  dump's folder isn't writable, the cache goes into the dump's existing workspace folder
  (`<data dir>/workspaces/<key>/`) instead, with the same layout.
- The cache is heap-derived data (class names, thread names, finding text). Treat it like the dump:
  untrusted input when read back, with every length bounds-checked, and never rendered as HTML.
- "Delete analysis" in the app must delete the sidecar too. Auto-purge does not reach it, because it's
  outside the workspace, and the doc for that setting should say so.
- New Rust dependencies must pass `cargo deny check licenses`. `flate2` and `serde_json` are already in
  the tree and are enough for step 1.

## Approaches considered

| | What's saved | Reopen | Size (3.6 GB dump) | Work |
|---|---|---|---|---|
| A | Whole engine state: index, tables, retention | Every view instant | 5–7 GB | Most |
| B | Only what the screens show | Story instant; deep views wait for a background re-index | A few MB | Least |
| **C (picked)** | B first, then A | B's result now, A's later | Both | Most, in two useful steps |

C was picked so the instant reopen ships soon and cheaply. Step 2 then shows whether instant deep
views are worth a sidecar bigger than the dump.

## The design

### Layout

A folder next to the dump, named after it:

```
statement-export-20261207-051400.hprof
statement-export-20261207-051400.hprof.heapai/
    stamp.json        identity of the dump this was made from + format version
    summary.json.gz   step 1: what the screens show
    index.bin         step 2: object index and tables, raw arrays
    retention.bin     step 2: dominator tree and retained sizes, raw arrays
```

For a `.gz` or `.zip`, the folder sits next to the archive the user opened, and the stamp describes the
archive. Reopening the archive then skips extraction too (my call: it's what the user picks in the file dialog).

Every file is written to a temp name in the same folder, then renamed. `stamp.json` is written last,
so a crash mid-write leaves no valid stamp and the next open ignores the folder.

### Is the cache still valid? (`stamp.json`)

The cache is valid only if all of these match:

- the format version (one integer, bumped whenever any saved structure or the engine's output changes);
- the dump's size in bytes;
- the dump's modified time;
- the SHA-256 of the dump's first 1 MiB and last 1 MiB;
- the settings that change results: the size model and the effective app packages.

The full-file SHA, when the existing background hash has finished, is stored too, so the cache can be
matched to the workspace. Checking costs two 1 MiB reads, not a scan. The modified time alone isn't
trusted, because copies and some tools keep it; the head and tail hash catches a replaced file of the
same size.

If anything doesn't match, or a file is missing or unreadable, the cache is a miss: the app analyses
fresh as today and rewrites the folder when done. The miss is silent; the reason is logged.

### Step 1: summary (approach B)

**Written** after the first full open finishes (after `prepare`: retention plus detectors), on a
background thread, so it never delays the first screen. It holds the engine's raw outputs, before any
display masking. Masking stays in the existing command code, which applies it to cached and live data alike:

- `Report` (summary, crash site, top classes) and `DumpCard`;
- `FindingReport`;
- thread overview, plus the stacks of every thread (226 threads is small; cap it at 5,000 threads
  with frames trimmed to 256, as the live stack view does);
- first page of the histogram in its default sort;
- first page of the dominator tree under the root;
- `RetentionSummary` and `class_retained` rows;
- the inferred app packages (so the story's app-frame marks match).

**On reopen with a valid cache**, `open_dump` returns the cached report at once. The commands above
answer from the summary. All other commands need the live heap: objects, fields, paths, values,
search, other histogram or dominator pages, and frame detail. A background job indexes the dump as today
and swaps in the live `HeapDump` when ready. Until then those commands wait for it. The status bar shows
"Loading the full heap in the background… N%". Cancel and opening another dump stop the job.

### Step 2: whole engine state (approach A)

On reopen the object index and retention arrays are mapped from `index.bin` and `retention.bin`, not
read, so opening costs time in proportion to the class and string tables, not the object count. The
live `HeapDump` exists at once, and the background re-index of step 1 goes away.

- `index.bin`: the object array (`ObjEntry` as raw little-endian records), classes with field layouts,
  strings, frames, traces, roots, thread roots, plus warnings and damage notes.
- `retention.bin`: `pre`, `idom`, `vertex`, `pred_off`, `pred`, `retained`, `dom_off`, `dom_child`,
  `class_rows`, `dangling`.
- Each array has an offset, a length and an element size in a header. The reader checks every one
  against the file size before mapping.
- Today `Index::objects` is a `Vec`. Step 2 needs it to be either a `Vec` or a mapped slice behind
  one type. That's the main engine change.
- Size budget: try to keep the two files under 1.5× the dump. If `pred`/`pred_off` push it over, drop them
  and rebuild them on the first GC-root path request.

## Left to the builder

- Exact JSON field names and the binary header layout, with one round-trip test per saved type.
- Whether step 1's waiting commands block or return a "still loading" error that the UI retries;
  blocking is the starting point (see Open questions).
- How the background job reports progress over the existing `Progress` channel.
- Tests: a cache hit returns the same report and findings as a fresh open of the same dump. A changed byte
  in the head or tail, a size or mtime change, a settings change, a truncated `summary.json.gz`, a missing
  `stamp.json` and a read-only folder each fall back correctly. "Delete analysis" removes the folder.

## Open questions for the user

1. After an instant reopen in step 1, should the background re-index start at once? Then deep views are
   likely ready when you click, but the laptop is busy for about 28 min. The alternative is to start it
   only when you first open a view that needs it, and wait then.
