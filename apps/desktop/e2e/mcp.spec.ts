import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

test.beforeEach(({ page }) => {
  page.on("pageerror", (e) => {
    throw e;
  });
});

test("an MCP session asks for approval: Deny has focus, the prompt is accessible, and answering closes it", async ({ page }) => {
  await page.goto("/?mock=mcp");
  const dialog = page.getByRole("dialog", { name: "Allow an AI agent to read this machine's heap analyses?" });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText("claude-code");
  await expect(dialog).toContainText("can be faked");
  await expect(dialog.getByRole("button", { name: "Deny" })).toBeFocused();
  const res = await new AxeBuilder({ page }).include("dialog").analyze();
  expect(res.violations).toEqual([]);
  await dialog.getByRole("button", { name: "Allow summaries" }).click();
  await expect(dialog).toBeHidden();
});
