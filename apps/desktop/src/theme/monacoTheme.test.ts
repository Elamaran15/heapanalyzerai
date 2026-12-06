import css from "./tokens.css?raw";
import { describe, expect, it, vi } from "vitest";

vi.mock("../monaco", () => ({ monaco: { editor: { defineTheme: vi.fn(), setTheme: vi.fn() } } }));
const { DEFS } = await import("./monacoTheme");

function tokens(theme: string): Record<string, string> {
  const m = css.match(new RegExp(String.raw`:root\[data-theme="${theme}"\]\s*\{([^}]*)\}`))!;
  const out: Record<string, string> = {};
  for (const d of m[1].matchAll(/--([\w-]+)\s*:\s*(#[0-9a-fA-F]{6})/g)) out[d[1]] = d[2].toLowerCase();
  return out;
}

describe.each(["dark", "light"] as const)("monaco %s colours match tokens.css", (theme) => {
  const t = tokens(theme);
  const d = DEFS[theme];
  it.each([
    ["bg", "canvas"], ["fg", "fg"], ["dim", "fg-faint"], ["sel", "select"], ["line", "line"],
    ["you", "you"], ["fw", "fw"], ["heat", "heat-1"], ["crash", "crash"], ["ai", "ai"],
  ] as const)("%s = --%s", (key, token) => {
    expect(d[key]).toBe(t[token]);
  });
});
