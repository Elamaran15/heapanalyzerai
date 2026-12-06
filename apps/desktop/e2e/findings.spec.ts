import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

test.beforeEach(({ page }) => {
  page.on("pageerror", (e) => {
    throw e;
  });
});
const ready = async (page: Page) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
};
const titles = (page: Page) => page.getByRole("table").locator("tbody tr td:nth-child(3)").allInnerTexts();
const detailTab = (page: Page, name: string) => page.getByRole("tablist", { name: "Finding detail" }).getByRole("tab", { name, exact: true });
const BIG = "512.0 MB of data was read fully into memory at once";
const SMALL = "4.0 MB of finished downloads stay in a static list";
const SUSPECT = "12,000 Session objects keep 3.0 MB alive; most are held through SessionRegistry.byUser";
const DEADLOCK = "2 threads are deadlocked, each waiting for the next (ReentrantLock)";

test("findings list: sort, filter, status, detector note", async ({ page }) => {
  await ready(page);
  await page.keyboard.press("Control+5");
  await expect(page.getByRole("tab", { name: "Findings" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("button", { name: "Findings", exact: true })).toHaveAttribute("aria-current", "page");
  await expect.poll(() => titles(page)).toEqual([BIG, DEADLOCK, SMALL, SUSPECT]);
  await expect(page.getByRole("columnheader", { name: /Severity/ })).toHaveAttribute("aria-sort", "descending");
  await expect(page.getByRole("row", { name: new RegExp(BIG) })).toContainText("Not assessed");
  await expect(page.getByRole("note")).toHaveText("1 detector did not finish: thread-local-growth (timed out).");

  await page.getByRole("button", { name: "Title" }).click();
  await expect(page.getByRole("columnheader", { name: /Title/ })).toHaveAttribute("aria-sort", "ascending");
  await expect.poll(() => titles(page)).toEqual([SUSPECT, DEADLOCK, SMALL, BIG]);
  await page.getByRole("button", { name: "Retained" }).click();
  await expect.poll(() => titles(page)).toEqual([BIG, SMALL, SUSPECT, DEADLOCK]);

  await page.getByRole("button", { name: /Critical/ }).click();
  await expect.poll(() => titles(page)).toEqual([SMALL, SUSPECT]);
  await page.getByRole("button", { name: /Critical/ }).click();
  await page.getByRole("searchbox", { name: "Filter findings" }).fill("static");
  await expect.poll(() => titles(page)).toEqual([SMALL]);
  await page.getByRole("searchbox", { name: "Filter findings" }).fill("");

  const status = page.getByRole("combobox", { name: `Status of ${SMALL}` });
  await status.selectOption("dismissed");
  // Kept per dump in local prefs, so it survives a reload.
  await ready(page);
  await page.keyboard.press("Control+5");
  await expect(page.getByRole("combobox", { name: `Status of ${SMALL}` })).toHaveValue("dismissed");
});

test("finding detail: walk the tabs, retention graph and table", async ({ page }) => {
  await ready(page);
  await page.keyboard.press("Control+5");
  await page.getByRole("button", { name: BIG }).click();
  await expect(page.getByRole("tab", { name: /^Critical: 512\.0 MB/ })).toHaveAttribute("aria-selected", "true");
  const tabs = page.getByRole("tablist", { name: "Finding detail" });
  const panel = page.locator("#fd-panel-Story");
  await expect(panel).toContainText("Share of the heap");
  await expect(panel.getByText(/^com\.acme\.download\.ArchiveDownloader\.fetch holds/)).toBeHidden();
  await panel.getByText("Technical").click();
  await expect(panel.getByText(/^com\.acme\.download\.ArchiveDownloader\.fetch holds/)).toBeVisible();

  await tabs.getByRole("tab", { name: "Story" }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(tabs.getByRole("tab", { name: "Evidence" })).toBeFocused();
  await expect(page.getByRole("tabpanel", { name: "Evidence" })).toContainText("Object byte[], 512.0 MB retained");
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("tabpanel", { name: "Code" })).toHaveText("This finding has no code location: it points at objects, not at a line or field in your code. Use Retention to see what holds them.");
  await page.keyboard.press("ArrowRight");
  const ret = page.getByRole("tabpanel", { name: "Retention" });
  const graph = ret.getByRole("group", { name: /Paths from GC roots/ });
  await expect(graph.getByRole("button")).toHaveCount(3);
  await expect(graph.locator("text", { hasText: "buffer" })).toBeVisible();

  // Keyboard: the root is first; Enter explains it, Right follows the reference.
  await graph.getByRole("button", { name: /^Thread GC root/ }).focus();
  await page.keyboard.press("Enter");
  await expect(ret.getByRole("status")).toContainText("Thread is a GC root (thread local)");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(graph.getByRole("button", { name: /^byte\[\] 512\.0 MB/ })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(ret.getByRole("status")).toContainText("ArchiveDownloader.buffer holds byte[] (512.0 MB retained)");

  await ret.getByRole("button", { name: "+1 more path" }).click();
  await expect(graph.getByRole("button")).toHaveCount(4);
  await expect(graph.getByRole("button", { name: /^DownloadCache GC root · size unknown \(system class\)/ })).toBeVisible();

  await ret.getByRole("button", { name: "Show as table" }).click();
  await expect(ret.getByRole("table", { name: /Path 1 of 2/ })).toContainText("buffer");
  await expect(ret.getByRole("table", { name: /Path 2 of 2/ })).toContainText("GC root: system class");

  await tabs.getByRole("tab", { name: "Values" }).click();
  await page.getByRole("tabpanel", { name: "Values" }).getByRole("button", { name: "Inspect 0x7f01b8" }).click();
  await expect(page.getByRole("complementary", { name: "Object inspector" })).toBeVisible();
  await page.keyboard.press("Escape");

  await tabs.getByRole("tab", { name: "Fix" }).click();
  await expect(page.getByRole("tabpanel", { name: "Fix" }).locator("pre").first()).toHaveText("byte[] body = in.readAllBytes();");
});

test("finding evidence opens Memory filtered to a class, and Code at a frame", async ({ page }) => {
  await ready(page);
  await page.keyboard.press("Control+5");
  await page.getByRole("button", { name: SMALL }).click();
  await detailTab(page, "Retention").click();
  await expect(page.getByRole("tabpanel", { name: "Retention" })).toHaveText("No single object to trace.");
  await detailTab(page, "Evidence").click();
  await expect(page.getByRole("tabpanel", { name: "Evidence" })).toContainText("Static field com.acme.download.DownloadCache.CACHE");
  await expect(page.getByRole("tabpanel", { name: "Evidence" })).toContainText("Elements: 1,024");
  await page.getByRole("button", { name: "Show com.acme.download.DownloadCache in Memory" }).click();
  await expect(page.getByRole("tab", { name: "Memory" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("searchbox", { name: "Filter classes" })).toHaveValue("com.acme.download.DownloadCache");

  await page.getByRole("tab", { name: /^Medium: / }).click();
  await detailTab(page, "Code").click();
  await page.getByRole("button", { name: "Show in Code: com.example.shop.files.ArchiveDownloader.readFully:88" }).click();
  await expect(page).toHaveURL(/#\/code\/com\.example\.shop\.files\.ArchiveDownloader:88$/);
});

test("dominator tree: expand, collapse and keyboard", async ({ page }) => {
  await ready(page);
  await page.keyboard.press("Control+4");
  await page.getByRole("button", { name: "Dominator tree" }).click();
  const tree = page.getByRole("treegrid", { name: "Dominator tree" });
  const owner = tree.getByRole("row", { name: /com\.acme\.download\.ArchiveDownloader/ });
  await expect(owner).toHaveAttribute("aria-expanded", "false");
  await owner.focus();
  await page.keyboard.press("ArrowRight");
  await expect(owner).toHaveAttribute("aria-expanded", "true");
  const child = tree.getByRole("row", { name: /^byte\[\]/ });
  await expect(child).toHaveAttribute("aria-level", "2");
  await page.keyboard.press("ArrowRight");
  await expect(child).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(owner).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(owner).toHaveAttribute("aria-expanded", "false");
  await expect(child).toHaveCount(0);
  await page.keyboard.press("ArrowDown");
  await expect(tree.getByRole("row", { name: /^java\.lang\.Class/ })).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("complementary", { name: "Object inspector" })).toContainText("0x7f0100");
});

for (const scheme of ["light", "dark"] as const) {
  test.describe(`axe ${scheme}`, () => {
    test.use({ colorScheme: scheme });
    const scan = async (page: Page) => {
      const res = await new AxeBuilder({ page }).analyze();
      expect(res.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(" | ")}`)).toEqual([]);
    };

    test("findings list, detail and dominator tree", async ({ page }) => {
      await ready(page);
      await expect(page.locator("html")).toHaveAttribute("data-theme", scheme);
      await page.keyboard.press("Control+5");
      await expect(page.getByRole("button", { name: BIG })).toBeVisible();
      await scan(page);
      await page.getByRole("button", { name: BIG }).click();
      await expect(page.locator("#fd-panel-Story")).toContainText("Share of the heap");
      await scan(page);
      await detailTab(page, "Retention").click();
      await page.getByRole("group", { name: /Paths from GC roots/ }).getByRole("button", { name: /^Thread GC root/ }).click();
      await expect(page.getByRole("tabpanel", { name: "Retention" }).getByRole("status")).toContainText("GC root");
      await scan(page);
      await page.getByRole("button", { name: "Show as table" }).click();
      await scan(page);
      await detailTab(page, "Fix").click();
      await scan(page);
      await page.keyboard.press("Control+4");
      await page.getByRole("button", { name: "Dominator tree" }).click();
      await page.getByRole("row", { name: /com\.acme\.download\.ArchiveDownloader/ }).click();
      await expect(page.getByRole("row", { name: /^byte\[\]/ })).toBeVisible();
      await scan(page);
    });
  });
}

test("a suspect shows its confidence, reason and GC-root route as text", async ({ page }) => {
  await ready(page);
  await page.keyboard.press("Control+5");
  await expect(page.getByRole("row", { name: new RegExp(SMALL) })).toContainText("High");
  await page.getByRole("button", { name: SUSPECT }).click();
  await expect(page.getByText("Confidence: Medium.")).toBeVisible();
  await expect(page.getByText("The memory layout points here; no known pattern explains it yet.")).toBeVisible();
  await detailTab(page, "Evidence").click();
  const panel = page.locator("#fd-panel-Evidence");
  await expect(panel).toContainText("Held through com.acme.session.SessionRegistry.byUser →");
  await expect(panel).toContainText("<img src=x onerror=alert(1)>Evil");
  expect(await page.locator("img[src=x]").count()).toBe(0);
  const axe = await new AxeBuilder({ page }).include(".fd-detail").analyze();
  expect(axe.violations).toEqual([]);
});
