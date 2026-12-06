import { expect, test } from "@playwright/test";

test("status bar keeps the egress promise", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await expect(page.getByRole("contentinfo")).toContainText("Nothing has left this computer");
});

test("the separator is focusable and ArrowLeft shrinks the side panel", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  const side = page.getByRole("complementary");
  const sep = page.getByRole("separator");
  const before = (await side.boundingBox())!.width;
  await sep.focus();
  await expect(sep).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect.poll(async () => (await side.boundingBox())!.width).toBeLessThan(before);
});

test("activity bar opens views as tabs and tabs close", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.getByRole("button", { name: "Threads", exact: true }).click();
  await expect(page.getByRole("tab", { name: "Threads" })).toHaveAttribute("aria-selected", "true");
  await page.getByRole("tab", { name: "Threads" }).locator(".shell-tab-close").click();
  await expect(page.getByRole("tab", { name: "Threads" })).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "Incident story" })).toHaveAttribute("aria-selected", "true");
});

test("tabs close from the keyboard", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.getByRole("button", { name: "Threads", exact: true }).click();
  await page.getByRole("button", { name: "Memory", exact: true }).click();
  await page.getByRole("tab", { name: /Memory/ }).focus();
  await page.keyboard.press("Delete");
  await expect(page.getByRole("tab", { name: /Memory/ })).toHaveCount(0);
  await page.getByRole("tab", { name: /Threads/ }).focus();
  await page.keyboard.press("Control+w");
  await expect(page.getByRole("tab", { name: /Threads/ })).toHaveCount(0);
});

test("deep links open tabs and tab activation updates the selection", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.evaluate(() => (window.location.hash = "#/threads/1"));
  await expect(page.getByRole("tab", { name: /Thread/ }).last()).toHaveAttribute("aria-selected", "true");
  await page.evaluate(() => (window.location.hash = "#/code/com/acme/Foo.java:7"));
  await expect(page.getByRole("tab", { name: /Code/ })).toHaveAttribute("aria-selected", "true");
  await page.getByRole("tab", { name: /Thread/ }).last().click();
  await expect.poll(() => page.evaluate(() => window.location.hash)).toBe("#/threads/1");
});

test("shell has landmarks and no serious axe violations", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await expect(page.getByRole("main")).toHaveCount(1);
  const { default: AxeBuilder } = await import("@axe-core/playwright");
  const res = await new AxeBuilder({ page }).include("header").include("nav").include("footer").include("[role=tablist]").analyze();
  expect(res.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
});
