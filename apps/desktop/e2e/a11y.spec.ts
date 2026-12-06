import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

// The theme preference defaults to "system", so emulating the colour scheme switches themes.
for (const scheme of ["light", "dark"] as const) {
  test.describe(scheme, () => {
    test.use({ colorScheme: scheme });

    const scan = async (page: Page) => {
      const res = await new AxeBuilder({ page }).analyze();
      expect(res.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(" | ")}`)).toEqual([]);
    };
    const open = async (page: Page) => {
      await page.goto("/");
      await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
      await expect(page.locator("html")).toHaveAttribute("data-theme", scheme);
      // Findings settle the story's layout; scan and click once they are in.
      await expect(page.getByRole("list", { name: "Biggest problems" })).toBeVisible();
    };
    const tab = (page: Page, key: string, name: string) =>
      page.keyboard.press(`Control+${key}`).then(() => expect(page.getByRole("tab", { name })).toHaveAttribute("aria-selected", "true"));

    test("story", async ({ page }) => {
      await open(page);
      await scan(page);
    });

    test("threads, expanded, with the inspector drawer open", async ({ page }) => {
      await open(page);
      await tab(page, "2", "Threads");
      const row = page.getByRole("treeitem", { name: /readFully/ });
      await expect(row).toBeVisible();
      await scan(page);
      await row.click();
      await page.getByRole("button", { name: "Inspect 0x7f01a0" }).click();
      await expect(page.getByRole("complementary", { name: "Object inspector" })).toContainText("0x7f01a0");
      await scan(page);
    });

    test("code", async ({ page }) => {
      await open(page);
      await tab(page, "3", "Code");
      await expect(page.locator(".monaco-editor .view-line").first()).toHaveText(/\S/);
      await scan(page);
    });

    test("memory", async ({ page }) => {
      await open(page);
      await tab(page, "4", "Memory");
      await expect(page.getByRole("table", { name: "Class histogram" }).getByRole("cell").first()).toBeVisible();
      await scan(page);
    });

    test("palette", async ({ page }) => {
      await open(page);
      await page.keyboard.press("Control+k");
      await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
      await scan(page);
    });

    test("glossary tooltip and page", async ({ page }) => {
      await open(page);
      await page.locator("article.story").getByRole("button", { name: "Shallow sizes" }).click();
      await expect(page.getByRole("status").filter({ hasText: "header and fields" })).toBeVisible();
      await scan(page);
      await page.keyboard.press("Control+k");
      await page.keyboard.type(">glossary");
      await page.keyboard.press("Enter");
      await expect(page.getByRole("heading", { level: 1, name: "Glossary" })).toBeVisible();
      await scan(page);
    });

    test("AI panel", async ({ page }) => {
      await open(page);
      await page.getByRole("button", { name: "AI assistant", exact: true }).click();
      await expect(page.getByRole("region", { name: "AI assistant" })).toBeVisible();
      await scan(page);
    });

    test("masked inspector row and the privacy dialogs", async ({ page }) => {
      await open(page);
      await tab(page, "2", "Threads");
      await page.getByRole("treeitem", { name: /readFully/ }).click();
      await page.getByRole("button", { name: "Inspect 0x7f01a0" }).click();
      await expect(page.getByRole("complementary", { name: "Object inspector" })).toContainText("sensitive field · hidden");
      await scan(page);
      await page.getByRole("button", { name: "Offline: offline mode is on. Change" }).click();
      await expect(page.getByRole("dialog", { name: "Allow network use?" })).toBeVisible();
      await scan(page);
      await page.keyboard.press("Escape");
      await page.keyboard.press("Control+k");
      await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
      await page.keyboard.type(">Delete this");
      await page.getByRole("option", { name: /Delete this analysis securely/ }).click();
      await expect(page.getByRole("dialog", { name: "Delete this analysis?" })).toBeVisible();
      await scan(page);
    });
  });
}
