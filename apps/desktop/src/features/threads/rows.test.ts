import { describe, expect, it } from "vitest";
import type { FrameView, Origin, ThreadStack } from "../../ipc/types";
import { buildRows, foldKeyOf, type Row } from "./rows";

const fr = (class_name: string, method: string, origin: Origin): FrameView => ({ class_name, method, source_file: null, line: null, native: false, locals: [], origin, locals_detail: [], retained_bytes: null });
const none = new Set<string>();
const shape = (rows: Row[]) => rows.map((r) => (r.kind === "fold" ? `fold(${r.count},${r.label})` : `${r.frame.method}${r.culprit ? "*" : ""}${r.oom ? "!" : ""}${r.depth ? "+" : ""}`));
// Newest first; the engine's folds for it are the two JDK runs.
const crash: ThreadStack = {
  frames: [
    fr("java.lang.OutOfMemoryError", "<init>", "jdk"),
    fr("java.util.Arrays", "copyOf", "jdk"),
    fr("java.io.InputStream", "transferTo", "jdk"),
    fr("com.example.shop.Downloader", "readFully", "app"),
    fr("com.example.shop.Job", "run", "app"),
    fr("java.util.concurrent.ThreadPoolExecutor", "runWorker", "jdk"),
    fr("java.lang.Thread", "run", "jdk"),
  ],
  folds: [
    { start: 1, end: 2, label: "JDK stream copy" },
    { start: 5, end: 6, label: "Thread pool" },
  ],
};

describe("buildRows", () => {
  it("entry order puts the entry point first and marks the culprit and the OOM frame", () => {
    expect(shape(buildRows(crash, { order: "entry", openFolds: none }))).toEqual([
      "fold(2,Thread pool)", "run", "readFully*", "fold(2,JDK stream copy)", "<init>!",
    ]);
  });
  it("newest order is the exact reverse", () => {
    expect(shape(buildRows(crash, { order: "newest", openFolds: none }))).toEqual(shape(buildRows(crash, { order: "entry", openFolds: none })).reverse());
  });
  it("an open fold emits its frames at depth 1, after its header in entry order", () => {
    const rows = buildRows(crash, { order: "entry", openFolds: new Set(["fold:1"]) });
    expect(shape(rows)).toEqual(["fold(2,Thread pool)", "run", "readFully*", "fold(2,JDK stream copy)", "transferTo+", "copyOf+", "<init>!"]);
    expect(rows[3]).toMatchObject({ kind: "fold", open: true, allJdk: true });
  });
  it("zero frames gives no rows", () => {
    expect(buildRows({ frames: [], folds: [] }, { order: "entry", openFolds: none })).toEqual([]);
  });
  it("a stack with no app frame has no culprit", () => {
    const s: ThreadStack = { frames: [fr("java.lang.Thread", "run", "jdk")], folds: [{ start: 0, end: 0, label: "Thread pool" }] };
    expect(buildRows(s, { order: "entry", openFolds: new Set(["fold:0"]) }).some((r) => r.kind === "frame" && r.culprit)).toBe(false);
  });
  it("an all-app stack has no folds and the top frame is the culprit", () => {
    const s: ThreadStack = { frames: [fr("com.example.shop.A", "a", "app"), fr("com.example.shop.B", "b", "app")], folds: [] };
    expect(shape(buildRows(s, { order: "newest", openFolds: none }))).toEqual(["a*", "b"]);
  });
  it("foldKeyOf names the fold that hides a frame, and none for a frame outside every fold", () => {
    expect(foldKeyOf(crash, 6)).toBe("fold:5");
    expect(foldKeyOf(crash, 1)).toBe("fold:1");
    expect(foldKeyOf(crash, 3)).toBeNull();
  });
});
