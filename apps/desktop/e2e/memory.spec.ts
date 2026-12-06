import { expect, test, type Page } from "@playwright/test";

test.beforeEach(({ page }) => {
  page.on("pageerror", (e) => {
    throw e;
  });
});
const ready = (page: Page) => expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
// Records every histogram_page query the UI sends.
const spy = (page: Page) =>
  page.evaluate(() => {
    const w = window as any;
    w.__queries = [];
    const inv = w.__TAURI_INTERNALS__.invoke;
    w.__TAURI_INTERNALS__.invoke = (cmd: string, args: any, ...r: any[]) => {
      if (cmd === "histogram_page") w.__queries.push(args.q);
      return inv(cmd, args, ...r);
    };
  });
const queries = (page: Page) => page.evaluate(() => (window as any).__queries as { sort: { by: string; desc: boolean }; rollup: string }[]);

test("UI renders the first page of a million-row (mocked) histogram quickly, and row 900,000 has the right name", async ({ page }) => {
  await page.goto("/?mock=big");
  await ready(page);
  // A UI-render check against a pre-warmed mock; engine latency is covered by the Rust cache test.
  const t0 = Date.now();
  await page.keyboard.press("Control+4");
  const grid = page.getByRole("table", { name: "Class histogram" });
  await expect(grid.getByRole("cell", { name: /^com\.big\./ }).first()).toBeVisible();
  expect(Date.now() - t0).toBeLessThan(300);
  await expect(grid).toHaveAttribute("aria-rowcount", "1000001");

  // The mock's rows are a formula of the index, so the expected order is computed here: shallow size descending, name breaks ties.
  const name = (i: number) => `com.big.p${i % 500}.Class${i}`;
  const shallow = (i: number) => (i * 104_729) % 5_000_000;
  const order = Array.from({ length: 1_000_000 }, (_, i) => i).sort((a, b) => shallow(b) - shallow(a) || (name(a) < name(b) ? -1 : 1));
  const at = 900_000;
  await page.getByTestId("mem-scroll").evaluate((el, y) => (el.scrollTop = y), at * 28 - 100);
  const row = grid.getByRole("row", { name: new RegExp(`^${name(order[at]).replaceAll(".", "\\.")} `) });
  await expect(row).toBeVisible();
  await expect(row).toHaveAttribute("aria-rowindex", String(at + 2));
});

test("sorting by objects asks the engine for it", async ({ page }) => {
  await page.goto("/?mock=big");
  await ready(page);
  await page.keyboard.press("Control+4");
  await expect(page.getByRole("cell", { name: /^com\.big\./ }).first()).toBeVisible();
  await spy(page);
  await page.getByRole("button", { name: "Objects" }).click();
  await expect(page.getByRole("columnheader", { name: "Objects" })).toHaveAttribute("aria-sort", "descending");
  await expect.poll(async () => (await queries(page)).some((q) => q.sort.by === "objects" && q.sort.desc)).toBe(true);
});

test("package roll-up toggles", async ({ page }) => {
  await page.goto("/");
  await ready(page);
  await page.keyboard.press("Control+4");
  await expect(page.getByRole("cell", { name: /\.\w+$/ }).first()).toBeVisible();
  await spy(page);
  const toggle = page.getByRole("button", { name: "Group by package" });
  await toggle.focus();
  await page.keyboard.press("Enter");
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByTestId("mem-count")).toContainText("packages");
  expect((await queries(page)).some((q) => q.rollup === "package")).toBe(true);
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(page.getByTestId("mem-count")).toContainText("classes");
});
