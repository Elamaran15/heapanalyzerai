import { describe, expect, it } from "vitest";
import { decorationsFor } from "./decorations";

describe("decorationsFor", () => {
  it("marks the crash line with a gutter glyph", () => {
    const [d] = decorationsFor([{ line: 88, kind: "crash", method: "run" }], 200);
    expect(d.range.startLineNumber).toBe(88);
    expect(d.options.glyphMarginClassName).toBe("gm-crash");
    expect((d.options.lineNumberHoverMessage as { value: string }).value).toBe("Crash site");
  });
  it("drops lines past the end of the file", () => {
    expect(decorationsFor([{ line: 201, kind: "crash" }, { line: 0, kind: "frame" }], 200)).toEqual([]);
  });
  it("escapes the method name in the hover", () => {
    const [d] = decorationsFor([{ line: 1, kind: "crash", method: "**x**" }], 5);
    expect((d.options.glyphMarginHoverMessage as { value: string }).value).toContain(String.raw`\*\*x\*\*`);
  });
});
