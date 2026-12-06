import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

test.beforeEach(({ page }) => {
  page.on("pageerror", (e) => {
    throw e;
  });
});

const openExport = async (page: Page) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+5");
  await page.getByRole("button", { name: "Export…" }).click();
  return page.getByRole("dialog", { name: "Export" });
};

test("export: preview per format and audience, save, close returns focus", async ({ page }) => {
  const dlg = await openExport(page);
  const frame = dlg.locator("iframe[title='Report preview']");
  await expect(frame).toHaveAttribute("sandbox", "");
  // The escaped text shows as text inside the sandboxed preview; nothing runs.
  await expect(page.frameLocator("iframe[title='Report preview']").locator("body")).toContainText("<script>alert(1)</script>");
  await expect(dlg.getByText("2 values masked (sensitive field, email).")).toBeVisible();

  await dlg.getByLabel("Jira").check();
  await dlg.getByLabel(/Customer-safe/).check();
  await expect(dlg.getByLabel("Export preview")).toContainText("Audience: customer_safe (jira)");
  await dlg.getByRole("button", { name: "Save…" }).click();
  await expect(dlg.getByText("Saved heap-report.txt")).toBeVisible();

  await dlg.getByRole("button", { name: "Close" }).click();
  await expect(dlg).toBeHidden();
  await expect(page.getByRole("button", { name: "Export…" })).toBeFocused();
});

for (const scheme of ["light", "dark"] as const) {
  test.describe(`axe ${scheme}`, () => {
    test.use({ colorScheme: scheme });
    test("export dialog", async ({ page }) => {
      const dlg = await openExport(page);
      await expect(dlg.getByText(/values masked/)).toBeVisible();
      const scan = async () => {
        // The sandboxed preview frame blocks axe injection by design; the report itself is a separate document.
        const res = await new AxeBuilder({ page }).setLegacyMode(true).options({ iframes: false }).analyze();
        expect(res.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(" | ")}`)).toEqual([]);
      };
      await scan();
      await dlg.getByLabel("Values CSV").check();
      await expect(dlg.getByLabel("Export preview")).toBeVisible();
      await scan();
    });
  });
}
