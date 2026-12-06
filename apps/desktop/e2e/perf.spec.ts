import { expect, test } from "@playwright/test";

// p95 of 50 expand/collapse toggles on 2,000 x 200 data, timed in the page with performance.now()
// from the click to the next frame after the DOM settles (so it excludes Playwright round trips).
test("expanding and collapsing a thread row stays under 200 ms (p95)", async ({ page }) => {
  await page.goto("/?mock=big");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+2");
  await expect(page.getByTestId("thread-count")).toHaveText("2000 of 2000 groups shown");
  const heads = page.locator(".th-head");
  await expect(heads.nth(1)).toBeVisible();
  const times: number[] = [];
  for (let i = 0; i < 50; i++) {
    // Re-query each time; the toggle must really flip aria-expanded or the timing is meaningless.
    const before = await heads.nth(1).getAttribute("aria-expanded");
    const t = await heads.nth(1).evaluate(async (el) => {
      const t0 = performance.now();
      (el as HTMLElement).click();
      await new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));
      return performance.now() - t0;
    });
    expect(await heads.nth(1).getAttribute("aria-expanded")).not.toBe(before);
    times.push(t);
  }
  const p95 = times.sort((a, b) => a - b)[Math.ceil(times.length * 0.95) - 1];
  console.log(`toggle p95 = ${p95.toFixed(1)} ms (max ${times[49].toFixed(1)})`);
  expect(p95).toBeLessThan(200);
});
