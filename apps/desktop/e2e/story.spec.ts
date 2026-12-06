import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

test("Ctrl Shift M switches Plain and Expert; Plain hides 0x ids", async ({ page }) => {
  await page.goto("/");
  const h1 = page.getByRole("heading", { level: 1 });
  await expect(h1).toHaveText("download-worker-3 ran out of memory while ArchiveDownloader.readFully was growing a 512 MB buffer.");
  const story = page.locator("article.story");
  await expect(story).toContainText("0x7f01a0");
  await page.keyboard.press("Control+Shift+M");
  await expect(h1).toContainText("copying data into one 512 MB block");
  await expect(story).not.toContainText("0x");
  await page.keyboard.press("Control+Shift+M");
  await expect(story).toContainText("0x7f01a0");
});

test("a citation opens the line in code", async ({ page }) => {
  await page.goto("/");
  await page.locator("article.story").getByRole("button", { name: "ArchiveDownloader.java:88" }).click();
  await expect(page.getByRole("tab", { name: /Code/ })).toHaveAttribute("aria-selected", "true");
});

test("a dump with no crash thread leads with its largest finding, and a later step opens the biggest holder", async ({ page }) => {
  await page.goto("/?mock=nocrash");
  const h1 = page.getByRole("heading", { level: 1 });
  await expect(h1).toContainText("No thread ran out of memory. The largest finding:");
  await expect(h1).toContainText("% of the heap).");
  const axe = await new AxeBuilder({ page }).analyze();
  expect(axe.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id)).toEqual([]);
  await expect(page.locator("article.story")).toContainText("Start with the largest finding:");
  await page.locator("article.story").getByRole("button", { name: /^Then look at / }).click();
  await expect(page.getByRole("complementary", { name: "Object inspector" })).toBeVisible();
});
