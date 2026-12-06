import { expect, test, type Page } from "@playwright/test";

const ready = (page: Page) => expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
test.beforeEach(({ page }) => {
  page.on("pageerror", (e) => {
    throw e;
  });
});

test("offline badge: turning it off asks first, turning it on does not", async ({ page }) => {
  await page.goto("/");
  await ready(page);
  const bar = page.getByRole("contentinfo");
  const badge = bar.getByRole("button", { name: "Offline: offline mode is on. Change" });
  await expect(badge).toHaveText("Offline");
  await badge.click();
  const dialog = page.getByRole("dialog", { name: "Allow network use?" });
  await expect(dialog.getByRole("button", { name: "Stay offline" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(badge).toBeFocused();
  await badge.click();
  await dialog.getByRole("button", { name: "Stay offline" }).click();
  await expect(badge).toHaveText("Offline");
  await badge.click();
  await dialog.getByRole("button", { name: "Allow network" }).click();
  const online = bar.getByRole("button", { name: "Online: offline mode is off. Change" });
  await expect(online).toHaveText("Online");
  await online.click();
  await expect(dialog).toBeHidden();
  await expect(badge).toHaveText("Offline");
});

test("a masked field stays hidden until revealed and re-masks when the inspector closes", async ({ page }) => {
  await page.goto("/");
  await ready(page);
  await page.keyboard.press("Control+2");
  await page.getByRole("treeitem", { name: /readFully/ }).click();
  const opener = page.getByRole("button", { name: "Inspect 0x7f01a0" });
  await opener.click();
  const drawer = page.getByRole("complementary", { name: "Object inspector" });
  const row = drawer.getByRole("row", { name: /password/ });
  await expect(row).toContainText("sensitive field · hidden");
  await expect(drawer).not.toContainText("hunter2");
  await row.getByRole("button", { name: "Reveal password (sensitive field). This is logged." }).click();
  await expect(row).toContainText("hunter2");
  await page.keyboard.press("Escape");
  await opener.click();
  await expect(drawer.getByRole("row", { name: /password/ })).toContainText("sensitive field · hidden");
  await expect(drawer).not.toContainText("hunter2");
});

test("secure delete from the palette returns to the welcome screen", async ({ page }) => {
  await page.goto("/");
  await ready(page);
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
  await page.keyboard.type(">Delete this");
  await page.getByRole("option", { name: /Delete this analysis securely…/ }).click();
  const dialog = page.getByRole("dialog", { name: "Delete this analysis?" });
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await dialog.getByRole("button", { name: "Delete securely" }).click();
  await expect(page.getByTestId("drop-zone")).toBeVisible();
});

test("a revealed value is masked again after navigating to a cached object", async ({ page }) => {
  await page.goto("/");
  await ready(page);
  await page.keyboard.press("Control+2");
  await page.getByRole("treeitem", { name: /readFully/ }).click();
  await page.getByRole("button", { name: "Inspect 0x7f01a0" }).click();
  const drawer = page.getByRole("complementary", { name: "Object inspector" });
  const next = drawer.getByRole("button", { name: /^Inspect password/ });
  // Visit the second object once so its fields are cached, then come back.
  await next.click();
  await expect(drawer.getByRole("row", { name: /password/ })).toContainText("sensitive field · hidden");
  await page.keyboard.press("Alt+ArrowLeft");
  await drawer.getByRole("button", { name: "Reveal password (sensitive field). This is logged." }).click();
  await expect(drawer).toContainText("hunter2");
  await next.click();
  await expect(drawer).not.toContainText("hunter2");
  await expect(drawer.getByRole("row", { name: /password/ })).toContainText("sensitive field · hidden");
});
