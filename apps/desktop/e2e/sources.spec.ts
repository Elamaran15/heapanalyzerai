import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

test("add a git source and a folder, reorder, remove", async ({ page }) => {
  await page.goto("/?mock=empty");
  const panel = page.getByRole("region", { name: "Sources" });
  await panel.getByRole("button", { name: "Add git repository" }).click();
  await panel.getByLabel("Repository URL").fill("https://github.com/acme/shop.git");
  await panel.getByLabel("Revision", { exact: true }).fill("main");
  await expect(panel.getByLabel("Remember on this computer")).toBeChecked();
  await panel.getByRole("button", { name: "Clone" }).click();
  await expect(panel.getByRole("progressbar")).toBeVisible();
  await expect(panel.getByText("https://github.com/acme/shop.git")).toBeVisible();
  await panel.getByRole("button", { name: "Add folder" }).click();
  await expect(panel.getByText("shop-api")).toBeVisible();
  const items = panel.getByRole("listitem");
  await expect(items).toHaveCount(2);
  await expect(items.first()).toContainText("github.com");
  await expect(panel.getByRole("button", { name: /^Move https.* up$/ })).toBeDisabled();
  await panel.getByRole("button", { name: /^Move https.* down$/ }).click();
  await expect(items.first()).toContainText("shop-api");
  await panel.getByRole("button", { name: /^Remove .*shop-api/ }).click();
  await expect(items).toHaveCount(1);
});

test("offline shows the message for a git source", async ({ page }) => {
  await page.goto("/?mock=offline");
  const panel = page.getByRole("region", { name: "Sources" });
  await panel.getByRole("button", { name: "Add git repository" }).click();
  await panel.getByLabel("Repository URL").fill("https://github.com/acme/shop.git");
  await panel.getByLabel("Revision", { exact: true }).fill("main");
  await panel.getByRole("button", { name: "Clone" }).click();
  await expect(page.getByRole("alert")).toContainText("Offline mode is on");
});

test("changing which packages are your code re-labels the call tree", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+2");
  await expect(page.locator(".th-node.o-app").first()).toBeVisible();
  await page.keyboard.press("Control+3");
  await expect(page.getByText("(guessed: connect sources or change this)")).toBeVisible();
  await page.getByRole("button", { name: "Change", exact: true }).click();
  await page.getByRole("textbox", { name: "Your code's packages" }).fill("org.nothing.here");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("(set by you)")).toBeVisible();
  const axe = await new AxeBuilder({ page }).analyze();
  expect(axe.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id)).toEqual([]);
  await page.keyboard.press("Control+2");
  // No frame is yours any more, so the stack folds into library runs.
  await expect(page.locator(".th-node.fold").first()).toBeVisible();
  await expect(page.locator(".th-node.o-app")).toHaveCount(0);
});
