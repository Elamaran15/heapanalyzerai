import type { Page } from "@playwright/test";

/** Measurable layout breaks on the current screen: text drawn outside its own box, and selects whose chevron tiles. */
export function scanBreaks(page: Page): Promise<{ spill: string[]; tiledSelect: string[] }> {
  return page.evaluate(() => {
    const spill: string[] = [];
    const tiledSelect: string[] = [];
    const label = (e: Element) => `${e.tagName.toLowerCase()}.${String((e as HTMLElement).className).split(" ")[0]} "${(e.textContent ?? "").trim().slice(0, 40)}"`;
    for (const e of document.querySelectorAll<HTMLElement>("body *")) {
      const r = e.getBoundingClientRect();
      if (!r.width || !r.height || e.closest(".monaco-editor") || e instanceof SVGElement) continue;
      const s = getComputedStyle(e);
      if (e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 2 && s.overflowX === "visible" && s.display !== "inline") spill.push(label(e));
      if (e.tagName === "SELECT" && s.backgroundImage !== "none" && s.backgroundRepeat !== "no-repeat") tiledSelect.push(label(e));
    }
    return { spill: [...new Set(spill)], tiledSelect };
  });
}
