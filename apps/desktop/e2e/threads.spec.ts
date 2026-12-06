import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

const ready = (page: Page) => expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
// A window error (e.g. "ResizeObserver loop") fails the test that caused it.
test.beforeEach(({ page }) => {
  page.on("pageerror", (e) => {
    throw e;
  });
});
const openThreads = async (page: Page, url = "/") => {
  await page.goto(url);
  await ready(page);
  await page.keyboard.press("Control+2");
  await expect(page.getByRole("tab", { name: "Threads" })).toHaveAttribute("aria-selected", "true");
};

test("the crashed thread is first and expanded", async ({ page }) => {
  await openThreads(page);
  const first = page.getByTestId("thread-group").first();
  await expect(first).toContainText("download-worker-3");
  await expect(first.getByRole("button", { expanded: true })).toBeVisible();
  await expect(first.getByRole("tree")).toBeVisible();
  await expect(first.getByText("Memory ran out here")).toBeVisible();
});

test("threads with the same stack share one row", async ({ page }) => {
  await openThreads(page);
  const row = page.getByTestId("thread-group").filter({ hasText: "http-nio-8080-exec" });
  await expect(row).toHaveCount(1);
  await expect(row).toContainText("2 threads, same stack");
});

test("the filter never hides silently", async ({ page }) => {
  await openThreads(page);
  await expect(page.getByTestId("thread-count")).toHaveText("6 of 6 groups shown");
  await page.getByRole("searchbox", { name: "Filter threads" }).fill("postgres");
  await expect(page.getByTestId("thread-group")).toHaveCount(1);
  await expect(page.getByTestId("thread-count")).toHaveText("1 of 6 groups shown");
});

test("a thread with no frames says so and has no stack", async ({ page }) => {
  await openThreads(page);
  await page.getByRole("searchbox", { name: "Filter threads" }).fill("Signal Dispatcher");
  const row = page.getByTestId("thread-group");
  await row.getByRole("button").click();
  await expect(row).toContainText("No stack recorded");
});

test("Ctrl K opens the palette from inside the filter", async ({ page }) => {
  await openThreads(page);
  await page.getByRole("searchbox", { name: "Filter threads" }).focus();
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
});

test("2,000 threads x 200 frames render a small window and scroll; hostile names stay literal", async ({ page }) => {
  const dialogs: string[] = [];
  page.on("dialog", (d) => {
    dialogs.push(d.message());
    void d.dismiss();
  });
  await openThreads(page, "/?mock=big");
  await expect(page.getByTestId("thread-count")).toHaveText("2000 of 2000 groups shown");
  const count = () => page.locator("[role=treeitem]").count();
  expect(await count()).toBeLessThan(100);
  expect(await page.getByTestId("thread-group").count()).toBeLessThan(100);
  await expect(page.getByText("<img src=x onerror=alert(1)>\\u202E").first()).toBeVisible();
  await expect(page.getByTestId("thread-scroll").getByText("big-thread-2", { exact: true })).toBeVisible();
  await page.getByTestId("thread-scroll").evaluate((e) => (e.scrollTop = 20000));
  await expect(page.getByTestId("thread-scroll").getByText("big-thread-2", { exact: true })).toHaveCount(0);
  await expect(page.getByTestId("thread-scroll").getByText("big-thread-5").first()).toBeVisible();
  expect(await count()).toBeLessThan(100);
  expect(await page.getByTestId("thread-group").count()).toBeLessThan(100);

  // The name stays literal in the palette and in the tab it opens.
  await page.keyboard.press("Control+k");
  await page.keyboard.type("@<img");
  await page.getByRole("dialog", { name: "Command palette" }).getByRole("option").first().click();
  await expect(page.getByRole("tab", { name: "<img src=x onerror=alert(1)>\\u202E" })).toBeVisible();
  expect(dialogs).toEqual([]);
});

test("the expanded view, with locals open, has no serious axe violations", async ({ page }) => {
  await openThreads(page);
  const row = page.getByRole("treeitem", { name: /readFully/ });
  await row.focus();
  await page.keyboard.press("Space");
  await expect(page.getByRole("table")).toBeVisible();
  const { default: AxeBuilder } = await import("@axe-core/playwright");
  const res = await new AxeBuilder({ page }).include(".th-view").analyze();
  expect(res.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
});

test("the flow map: arrows move between nodes, Enter opens the frame, the table lists the same paths", async ({ page }) => {
  await openThreads(page);
  await page.getByRole("button", { name: "Flow map" }).click();
  const nodes = page.locator(".th-flow-node");
  await expect(nodes.first()).toBeVisible();
  const first = nodes.first();
  await first.focus();
  const before = await first.getAttribute("data-id");
  await page.keyboard.press("ArrowRight");
  await expect(page.locator(".th-flow-node:focus")).not.toHaveAttribute("data-id", before!);
  await page.keyboard.press("ArrowLeft");
  await expect(page.locator(".th-flow-node:focus")).toHaveAttribute("data-id", before!);

  await page.getByRole("button", { name: "Show as table" }).click();
  const table = page.getByRole("table", { name: "Call paths shared by threads" });
  await expect(table).toContainText("Thread pool › ExportJob.run › ArchiveDownloader.download › ArchiveDownloader.readFully");
  await page.getByRole("button", { name: "Show as map" }).click();

  await page.getByRole("button", { name: /^ArchiveDownloader\.readFully/ }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("tab", { name: /Code/ })).toHaveAttribute("aria-selected", "true");
  await expect(page).toHaveURL(/#\/code\/com\.example\.shop\.files\.ArchiveDownloader:88$/);
  await expect(page.locator(".monaco-editor .current-line").first()).toBeVisible();
  await expect(page.locator(".monaco-editor .line-numbers.active-line-number")).toHaveText("88");
});

test("the inspector opens from a local, follows buf, Alt+Left returns, Escape closes and restores focus", async ({ page }) => {
  await openThreads(page);
  const row = page.getByRole("treeitem", { name: /readFully/ });
  await expect(row).toBeVisible();
  await expect(row).toHaveAttribute("aria-expanded", "false");
  await row.click();
  await expect(row).toHaveAttribute("aria-expanded", "true");
  const opener = page.getByRole("button", { name: "Inspect 0x7f01a0" });
  await opener.click();
  const drawer = page.getByRole("complementary", { name: "Object inspector" });
  await expect(drawer).toBeFocused();
  await expect(drawer).toContainText("0x7f01a0");
  // Heap-derived names are shown literally.
  await expect(drawer).toContainText("<b>x</b>\\u202E");
  await drawer.getByRole("button", { name: /^Inspect buf/ }).click();
  await expect(drawer).toContainText("0x7f01b8");
  await expect(drawer).toContainText("No fields: array of 536,870,912 elements.");
  await page.keyboard.press("Alt+ArrowLeft");
  await expect(drawer).toContainText("0x7f01a0");
  await expect(drawer.getByRole("button", { name: /^Inspect buf/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(drawer).toHaveCount(0);
  await expect(opener).toBeFocused();
});

test("deadlocked threads are marked and link to their owner", async ({ page }) => {
  await openThreads(page);
  // download-worker-1 and -2 share a stack, but each deadlocked thread gets its own row.
  const locked = page.getByTestId("thread-group").filter({ has: page.getByTestId("thread-deadlock") });
  await expect(locked).toHaveCount(2);
  const row = locked.filter({ has: page.locator(".th-title", { hasText: /^download-worker-1$/ }) });
  await expect(row.getByTestId("thread-deadlock")).toHaveText("Deadlock");
  await row.getByRole("button", { expanded: false }).first().click();
  await expect(row.getByTestId("thread-wait")).toHaveText("Waiting for a ReentrantLock held by download-worker-2");
  await row.getByRole("button", { name: "download-worker-2" }).click();
  const owner = locked.filter({ has: page.locator(".th-title", { hasText: /^download-worker-2$/ }) });
  await expect(owner.getByTestId("thread-wait")).toHaveText("Waiting for a ReentrantLock held by download-worker-1");
  await expect(locked.locator("img")).toHaveCount(0);
  const axe = await new AxeBuilder({ page }).include(".th-list").analyze();
  expect(axe.violations).toEqual([]);
});

test("threads can be ordered by what they keep alive", async ({ page }) => {
  await openThreads(page);
  await page.getByRole("combobox", { name: "Sort threads" }).selectOption("memory");
  await expect(page.getByTestId("thread-group").first()).toContainText("download-worker-3");
  await expect(page.getByTestId("thread-group").first()).toContainText("kept alive");
});

test("thread rows fit a small window without sideways scrolling", async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await openThreads(page);
  const scroll = page.getByTestId("thread-scroll");
  await expect(page.getByTestId("thread-deadlock").first()).toBeVisible();
  const over = await scroll.evaluate((s) => {
    const r = s.getBoundingClientRect();
    return [...s.querySelectorAll("*")].filter((e) => e.getBoundingClientRect().right > r.right + 1).map((e) => `${e.tagName}.${e.className}`).slice(0, 6);
  });
  expect(over).toEqual([]);
  expect(await scroll.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(1);
});

test("a thread opens into code, named variables and sizes", async ({ page }) => {
  await openThreads(page);
  const first = page.getByTestId("thread-group").first();
  const frame = first.getByRole("treeitem").filter({ hasText: "readFully" }).first();
  await expect(frame).toContainText("Kept alive 32 B");
  await frame.click();
  await expect(first.locator(".th-code-line.at")).toContainText("► 88");
  await expect(first.locator(".th-var")).toHaveText("buffer = ");
  await expect(first.getByRole("button", { name: "Open file" })).toBeVisible();
  const axe = await new AxeBuilder({ page }).include(".th-list").analyze();
  expect(axe.violations).toEqual([]);
});
