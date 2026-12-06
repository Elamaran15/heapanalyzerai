import { expect, test } from "@playwright/test";

test("Ctrl K opens the palette, @ finds a thread, Enter opens it, Escape returns focus", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  const opener = page.getByRole("button", { name: "Open heap dump" });
  await opener.focus();
  await page.keyboard.press("Control+k");
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await expect(dialog).toBeVisible();
  await page.keyboard.type("@download");
  await expect(dialog.getByRole("option", { name: "download-worker-3" })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("tab", { name: /download-worker-3/ })).toHaveAttribute("aria-selected", "true");

  await opener.focus();
  await page.keyboard.press("Control+k");
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(opener).toBeFocused();
});

test("shortcuts switch views and toggle the side panel", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+2");
  await expect(page.getByRole("tab", { name: "Threads" })).toHaveAttribute("aria-selected", "true");
  const side = page.getByRole("complementary");
  await expect(side).toBeVisible();
  await page.keyboard.press("Control+b");
  await expect.poll(async () => (await side.boundingBox())?.width ?? 0).toBeLessThan(5);
  await page.keyboard.press("Control+b");
  await expect.poll(async () => (await side.boundingBox())?.width ?? 0).toBeGreaterThan(50);
});

test("# lists classes and > lists commands", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+Shift+p");
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await page.keyboard.type(">threads");
  await expect(dialog.getByRole("option", { name: /Go to Threads/ })).toBeVisible();
  await page.keyboard.press("Control+a");
  await page.keyboard.type("#order");
  await expect(dialog.getByRole("option").first()).toBeVisible();
});

test("re-pressing Ctrl K keeps focus restore, and shortcuts are inert behind the palette", async ({ page }) => {
  const errors: string[] = [];
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  const opener = page.getByRole("button", { name: "Open heap dump" });
  await opener.focus();
  await page.keyboard.press("Control+k");
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.keyboard.press("Control+2");
  await expect(page.getByRole("tab", { name: "Threads" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(opener).toBeFocused();
  expect(errors).toEqual([]);
});

test("typing shows a search hit and Enter navigates to it", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+k");
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await page.keyboard.type("exportjob");
  await expect(dialog.getByRole("option", { name: /ExportJob\.java/ })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "Code" })).toHaveAttribute("aria-selected", "true");
  await expect(page).toHaveURL(/#\/code\/com\.example\.shop\.files\.ExportJob/);
});
