import css from "./tokens.css?raw";
import { describe, expect, it } from "vitest";


function block(theme: "dark" | "light"): Record<string, string> {
  const m = css.match(new RegExp(String.raw`:root\[data-theme="${theme}"\]\s*\{([^}]*)\}`));
  if (!m) throw new Error(`no ${theme} block in tokens.css`);
  const out: Record<string, string> = {};
  for (const d of m[1].matchAll(/--([\w-]+)\s*:\s*(#[0-9a-fA-F]{6})\s*;/g)) out[d[1]] = d[2];
  return out;
}

function lum(hex: string): number {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const [r, g, b] = c.map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function ratio(a: string, b: string): number {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

const TEXT = ["fg", "fg-dim", "fg-faint", "you", "fw", "heat-1", "heat-2", "crash", "ai"];
const SURFACES = ["chrome", "panel", "canvas", "raised", "select"];

describe.each(["dark", "light"] as const)("%s theme contrast", (theme) => {
  const t = block(theme);
  it("defines every token", () => {
    for (const k of [...TEXT, ...SURFACES, "line"]) expect(t[k], k).toBeDefined();
  });
  for (const fg of TEXT)
    for (const bg of SURFACES)
      it(`${fg} on ${bg} >= 4.5`, () => {
        expect(ratio(t[fg], t[bg])).toBeGreaterThanOrEqual(4.5);
      });
});

// .btn-primary draws var(--canvas) text on var(--you).
describe.each(["dark", "light"] as const)("%s btn-primary", (theme) => {
  it("canvas on you >= 4.5", () => {
    const t = block(theme);
    expect(ratio(t["canvas"], t["you"])).toBeGreaterThanOrEqual(4.5);
  });
});
