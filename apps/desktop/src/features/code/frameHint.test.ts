import { describe, expect, it } from "vitest";
import type { LocalRef } from "../../ipc/types";
import { frameHint } from "./frameHint";

const text = (t: string, masked = false) => ({ text: t, truncated: false, masked, reasons: masked ? (["password"] as const).slice() : [], untrusted: true as const });
const local = (class_name: string, preview: LocalRef["preview"] = null): LocalRef => ({ object_id: 1, class_name, shallow_bytes: 24, retained_bytes: null, largest_reachable: null, preview });

describe("frameHint", () => {
  const locals = [
    local("com.example.app.Order"),
    local("java.lang.String", text("batch-0000-1111-2222-333344445555")),
    local("java.lang.String", text("hunter2", true)),
    local("java.util.ArrayList"),
    local("java.lang.Long"),
    local("io.x.Scope$$Lambda$2048+0x00000008"),
  ];

  it("lists what the frame holds, short values only, at most four", () => {
    expect(frameHint(locals)).toBe('holds Order, String = "batch-0000-1111-2222-33…", String, ArrayList +2 more');
  });

  it("never shows masked text", () => {
    expect(frameHint(locals)).not.toContain("hunter2");
  });

  it("uses summarised values when they are known, never masked ones", () => {
    const ls = [local("java.lang.Long"), local("java.util.ArrayList")];
    ls[0].object_id = 7;
    ls[1].object_id = 8;
    const described = new Map([[7, { text: "4242", masked: false }], [8, { text: "ArrayList[5]", masked: false }]]);
    expect(frameHint(ls, described)).toBe("holds Long = 4242, ArrayList[5]");
    expect(frameHint(ls, new Map([[7, { text: "secret", masked: true }]]))).toBe("holds Long, ArrayList");
  });

  it("is empty for a frame that holds nothing", () => {
    expect(frameHint([])).toBe("");
  });
});
