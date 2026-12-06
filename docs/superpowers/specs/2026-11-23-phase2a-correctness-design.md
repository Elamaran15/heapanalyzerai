# Phase 2a: correctness fixes — design

Date: 2026-11-23. Status: approved approach, design for approval.
Part of phase 2 (the engine). Phase 2b (suspects no rule covers) and 2c (thread analysis) get their own designs.

## Intent

The story, the call stacks and the next steps all rest on one judgement: which frames are *your* code. Today that
judgement is wrong in both directions, and a dump with no crash thread gets an empty story. Fix both so the app gives
a valid answer on any application's dump.

## What is wrong today

1. `heap_core::threads::infer_app_packages` (threads.rs:347) treats every non-JDK package seen on a stack as an
   app package, except anything under `org.*`:
   - code under `org.yourcompany` is never "yours";
   - libraries such as `com.fasterxml.jackson`, `io.netty`, `com.google.*` and `ch.qos.logback` are "yours".

   That label (`Origin::App/Lib/Jdk`) drives the call-stack colours, the crash site's "last line of your code", the
   story and the "Send this to the owners of …" step.
2. With no crash thread (a dump taken on demand, for example with `jmap`), the story's headline is "No thread was
   running out of memory…". Its only next step is to capture another dump, even though the engine knows what holds
   the memory.

## Goals

- "Your code" is right whether or not sources are connected, and the user can correct it.
- A dump without a crash thread still gets a story that names what holds the memory.

## Non-goals

- New detectors, confidence, thread memory (phases 2b/2c).
- Changing how the crash site itself is found.

## Approaches considered (the founder picked 3)

1. **Known-library list only.** No setup, but an unusual library is misread as app code.
2. **Source tree only.** Exact, but nothing improves without sources.
3. **Both, plus an override (chosen).** User setting first, then the packages in the connected sources, then
   inference that skips a built-in list of known library packages.

## Design

### Which packages are "yours", in order

1. **User setting.** `app_packages: Vec<String>` in the privacy settings file (`crates/privacy/src/settings.rs`,
   `#[serde(default)]`), shared across dumps. When non-empty it wins.
2. **Connected sources.** The package of every class in the connected source sets (from the desktop `SourceIndex`).
3. **Inference.** Today's common-prefix grouping over classes seen on thread stacks, with two changes:
   - `org.*` is no longer skipped;
   - classes under a built-in `LIBRARY_PREFIXES` list are skipped. The list is a `const &[&str]` in heap-core,
     covering about 60 prefixes, for example: `org.springframework`, `org.apache`, `org.hibernate`, `org.eclipse`,
     `org.jboss`, `org.slf4j`, `org.junit`, `org.postgresql`, `org.h2`, `org.yaml`, `io.netty`, `io.micrometer`,
     `io.grpc`, `io.reactivex`, `reactor.`, `com.fasterxml`, `com.google`, `com.zaxxer`, `com.mysql`, `ch.qos.logback`,
     `okhttp3`, `okio`, `retrofit2`, `kotlin`, `kotlinx`, `scala`, `akka`, `lombok`, `net.bytebuddy`, `javassist`,
     `feign`, `brave`, `zipkin2`, `software.amazon`, `com.amazonaws`, `com.azure`, `com.microsoft.azure`.

   A prefix matches a whole package segment only, so `com.googlex` does not match `com.google`.

`heap-core`: `HeapDump` gets `pub fn set_app_packages(&self, pkgs: Option<Vec<String>>)`. `Some` = the desktop's
answer from steps 1–2; `None` = infer (step 3). The cached `app_packages` becomes replaceable (an `RwLock`, not a
`OnceLock`), so connecting sources after opening a dump re-labels the frames. The CLI and the MCP server always use
step 3.

`desktop`:
- after opening a dump, and whenever sources are connected, changed or removed, it computes the packages (setting,
  else sources) and calls `set_app_packages`;
- the UI then drops its cached thread and story queries, as it already does when sources change.

### Where the user sees and corrects it

In the Sources side panel, one line under the source list:

```
Your code: com.acme.shop, com.acme.common   (from your sources)   [Change]
```

- The label says *(from your sources)*, *(guessed: connect sources or change this)* or *(set by you)*.
- **Change** opens a text box (comma-separated packages) with **Save** and **Use automatic**.
- A new command `app_packages() -> { packages, source: "setting" | "sources" | "guessed" }` feeds this line, and
  `set_app_packages_setting(Vec<String>)` saves it. An empty list means automatic.
- Package text is trimmed and validated as a Java package name; anything else is refused with a plain message.

### Story when there is no crash thread

- **Headline**, both modes:
  - "No thread ran out of memory. The biggest holder is {Class}, keeping {pct}% of the heap alive."
  - `{Class}` is the short class name of the top dominator (largest retained size) from the existing `dominators`
    command. The percentage is of the dump's shallow total, as the existing story already uses.
  - If memory analysis has not finished yet, the headline is "No thread ran out of memory when this dump was taken."
- **Next steps**:
  1. "Look at {Class}: it keeps {size} alive." The evidence line says "Largest retained size in the dump", and the
     step links to that object in the inspector.
  2. "Then {title of the largest finding}" if there are findings, linking to the finding.
  3. The existing capture tip (`-XX:+HeapDumpOnOutOfMemoryError`) last.
- No crash tags are shown (unchanged).

## Constraints

- Class names and finding titles are dump text: shown only through the existing escaping, never as HTML.
- No new dependencies.
- The default (no setting, no sources) must never be worse than today on the synthetic dumps:
  `com.example.*` is still found.

## Tests the plan must include

- Inference:
  - `org.acme.shop` is app code;
  - `com.fasterxml.jackson` and `io.netty` are libraries;
  - `com.googlex.app` is not matched by `com.google`;
  - today's `com.example.shop` case still holds.
- Precedence: setting > sources > inference. `set_app_packages` after the first use re-labels origins.
- Settings: an old settings file without `app_packages` loads, and invalid package text is refused.
- Desktop: packages computed from a source set.
- UI: the no-crash headline with and without a top dominator; the next-steps order; the Sources line with its three
  labels and the Change flow (vitest + one e2e with axe).

## Left to the builder

The exact wording of error messages, the final list of library prefixes (keep it to well-known libraries), and how
the Change box is laid out in the existing panel style.
