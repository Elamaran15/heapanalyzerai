import { expect, test } from "@playwright/test";

test("opens the mock dump", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
});
