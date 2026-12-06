import { expect, test } from "@playwright/test";

const call = (page: import("@playwright/test").Page, cmd: string, args: object) =>
  page.evaluate(([c, a]) => (window as any).__TAURI_INTERNALS__.invoke(c, a), [cmd, args] as const);

test("mock serves the retention commands", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  const root = await call(page, "dominators", { parent: null, offset: 0, limit: 50 });
  expect(root.rows).toHaveLength(2);
  const paths = await call(page, "retention_paths", { objectId: 0x7f01b8, maxPaths: 3 });
  expect(paths.weak_only).toBe(false);
  const hops = paths.paths[0];
  expect(hops[hops.length - 1].class_name).toBe("byte[]");
});
