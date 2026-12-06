import { describe, expect, it } from "vitest";
import { parseHash, toHash } from "./router";

describe("router", () => {
  it("round-trips a thread frame", () => {
    expect(toHash({ thread: 31, frame: 5 })).toBe("#/threads/31/frame/5");
    expect(parseHash("#/threads/31/frame/5")).toEqual({ thread: 31, frame: 5 });
  });
  it("round-trips a thread, a file with a line, and an object", () => {
    for (const t of [{ thread: 31 }, { file: "com/acme/Foo.java", line: 88 }, { file: "C:/src/My App/Foo.java" }, { object: 0x7f01b8 }]) {
      expect(parseHash(toHash(t))).toEqual(t);
    }
    expect(toHash({ object: 0x7f01b8 })).toBe("#/object/0x7f01b8");
    expect(toHash({ file: "a/B.java", line: 88 })).toBe("#/code/a/B.java:88");
  });
  it("returns null for unknown or malformed hashes", () => {
    for (const h of ["", "#", "#/nope", "#/threads/x", "#/threads/-1", "#/threads/3/frame/", "#/object/zz", "#/code/", "#/threads/1/2/3"]) {
      expect(parseHash(h)).toBeNull();
    }
  });
});
