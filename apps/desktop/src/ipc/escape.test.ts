import { describe, expect, it } from "vitest";
import { crashHoverMarkdown, escapeMarkdown, visibleText } from "./escape";

describe("escapeMarkdown", () => {
  it("escapes markdown syntax", () => {
    expect(escapeMarkdown("**[x](y)**")).toBe("\\*\\*\\[x\\]\\(y\\)\\*\\*");
  });
  it("flattens newlines so no block structure can form", () => {
    const out = escapeMarkdown("foo\n===");
    expect(out).not.toMatch(/[\r\n]/);
    expect(out).toBe("foo \\=\\=\\=");
  });
});

describe("escapeMarkdown autolinks", () => {
  it("breaks URL and mail autolinks", () => {
    expect(escapeMarkdown("https://x")).toBe("https\\://x");
    expect(escapeMarkdown("a@b")).toBe("a\\@b");
  });
});

describe("visibleText invisible format characters", () => {
  it("shows tag characters, soft hyphen and other invisibles as code points", () => {
    expect(visibleText("a\u{E0069}b­c؜d᠎e￹f").text).toBe("a\\uE0069b\\u00ADc\\u061Cd\\u180Ee\\uFFF9f");
  });
});

describe("crashHoverMarkdown", () => {
  it("shows bidi chars literally and stays single-line", () => {
    const out = crashHoverMarkdown("a\u202Eb\n===");
    expect(out).not.toContain(String.fromCharCode(0x202e));
    expect(out).toContain("\\\\u202E");
    expect(out).not.toMatch(/[\n]/);
  });
});

describe("visibleText", () => {
  it("shows bidi controls as escapes", () => {
    expect(visibleText("a\u202Eb").text).toBe("a\\u202Eb");
  });
  it("shows control chars as escapes", () => {
    expect(visibleText("a\u0000b\n").text).toBe("a\\u0000b\\u000A");
  });
  it("truncates long text", () => {
    expect(visibleText("x".repeat(600)).truncated).toBe(true);
    expect(visibleText("x".repeat(600)).text.length).toBe(500);
    expect(visibleText("short").truncated).toBe(false);
  });
});
