import { beforeEach, describe, expect, it } from "vitest";
import { sanitizeSizes, useWorkspace } from "./workspace";
import { useSelection } from "./selection";

beforeEach(() => {
  useWorkspace.setState({ tabs: [{ id: "story", kind: "story", title: "Incident story" }], active: "story", sizes: {} });
  useSelection.setState({ thread: undefined, frame: undefined, object: undefined, file: undefined, line: undefined, past: [], future: [] });
});

describe("workspace", () => {
  it("opens, activates and closes tabs", () => {
    const w = useWorkspace.getState();
    w.open({ id: "threads", kind: "threads", title: "Threads" });
    w.open({ id: "threads", kind: "threads", title: "Threads" });
    expect(useWorkspace.getState().tabs.map((t) => t.id)).toEqual(["story", "threads"]);
    expect(useWorkspace.getState().active).toBe("threads");
    useWorkspace.getState().close("threads");
    expect(useWorkspace.getState().active).toBe("story");
    useWorkspace.getState().close("story");
    expect(useWorkspace.getState().active).toBe("");
  });
});

describe("selection", () => {
  it("replaces the target and walks back and forward", () => {
    const s = () => useSelection.getState();
    s().select({ thread: 1, frame: 2 });
    s().select({ file: "A.java", line: 9 });
    expect(s().thread).toBeUndefined();
    s().back();
    expect(s()).toMatchObject({ thread: 1, frame: 2 });
    s().forward();
    expect(s()).toMatchObject({ file: "A.java", line: 9 });
    s().back();
    s().select({ thread: 5 });
    expect(s().future).toEqual([]);
  });
});

describe("reset and sizes", () => {
  it("workspace.reset returns to the story tab and keeps sizes", () => {
    useWorkspace.getState().open({ id: "threads", kind: "threads", title: "Threads" });
    useWorkspace.getState().setSizes("main", [30, 70]);
    useWorkspace.getState().reset();
    expect(useWorkspace.getState()).toMatchObject({ active: "story", sizes: { main: [30, 70] } });
    expect(useWorkspace.getState().tabs).toHaveLength(1);
  });
  it("selection.reset clears the target and history", () => {
    useSelection.getState().select({ thread: 1 });
    useSelection.getState().select({ file: "A", line: 2 });
    useSelection.getState().reset();
    expect(useSelection.getState()).toMatchObject({ thread: undefined, file: undefined, line: undefined, past: [], future: [] });
  });
  it("sanitizeSizes rejects junk and normalises", () => {
    expect(sanitizeSizes(undefined, 2)).toBeUndefined();
    expect(sanitizeSizes([1], 2)).toBeUndefined();
    expect(sanitizeSizes([NaN, 50], 2)).toBeUndefined();
    expect(sanitizeSizes(["a", 50], 2)).toBeUndefined();
    expect(sanitizeSizes([0, 0], 2)).toBeUndefined();
    expect(sanitizeSizes([20, 60], 2)).toEqual([25, 75]);
  });
});
