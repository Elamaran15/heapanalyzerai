import { expect, test } from "@playwright/test";

test("a glossary term opens by keyboard and Escape closes it", async ({ page }) => {
  await page.goto("/");
  const term = page.locator("article.story").getByRole("button", { name: "OutOfMemoryError" });
  await term.focus();
  await page.keyboard.press("Enter");
  await expect(term).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("status").filter({ hasText: "Java raises" })).toBeHidden(); // expert wording by default
  await expect(page.getByRole("status").filter({ hasText: "allocation cannot be satisfied" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(term).toHaveAttribute("aria-expanded", "false");
  await expect(term).toBeFocused();
});

test("the palette opens the glossary page", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.keyboard.type(">glossary");
  await page.getByRole("option", { name: /Open glossary/ }).click();
  await expect(page.getByRole("tab", { name: /Glossary/ })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("heading", { level: 1, name: "Glossary" })).toBeVisible();
  await expect(page.getByRole("definition").filter({ hasText: "every path from the GC roots" })).toBeVisible();
});

test("a term inside the call tree is not covered by the rows below it", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+2");
  const row = page.getByRole("treeitem", { name: /readFully/ });
  await row.focus();
  await page.keyboard.press("Space");
  await page.getByRole("columnheader", { name: "Size", exact: true }).getByRole("button").click();
  const pop = page.getByRole("status").filter({ hasText: "excluding referenced objects" });
  await expect(pop).toBeVisible();
  const box = (await pop.boundingBox())!;
  const top = await page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.closest(".term-pop") != null, [box.x + box.width / 2, box.y + box.height - 4]);
  expect(top).toBe(true);
});
