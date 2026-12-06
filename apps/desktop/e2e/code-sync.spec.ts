import { expect, test, type Page } from "@playwright/test";

const openFromThreads = async (page: Page) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+2");
  const group = page.getByTestId("thread-group").filter({ hasText: "http-nio-8080-exec" });
  await group.getByRole("button").first().click();
  const row = group.getByRole("treeitem", { name: /findByCustomer/ });
  await row.focus();
  await page.keyboard.press("Enter");
};

test("Enter on a frame shows that thread's stack with the frame selected; Alt+Left goes back", async ({ page }) => {
  await openFromThreads(page);
  await expect(page.getByRole("tab", { name: "Code" })).toHaveAttribute("aria-selected", "true");
  const pane = page.getByRole("region", { name: "Call stack" });
  await expect(pane).toContainText("http-nio-8080-exec-4");
  await expect(pane).not.toContainText("download-worker-3");
  await expect(pane.getByRole("button", { name: /findByCustomer/ })).toHaveAttribute("aria-current", "true");
  const find = pane.getByRole("button", { name: /findByCustomer/ });
  const other = pane.getByRole("button", { name: /OrderService ?\.history/ });
  await other.click();
  await expect(other).toHaveAttribute("aria-current", "true");
  await expect(find).not.toHaveAttribute("aria-current", "true");
  await page.keyboard.press("Alt+ArrowLeft");
  await expect(find).toHaveAttribute("aria-current", "true");
  await expect(find).toHaveAttribute("tabindex", "0");
  await page.keyboard.press("Alt+ArrowRight");
  await expect(other).toHaveAttribute("aria-current", "true");
  await expect(other).toHaveAttribute("tabindex", "0");
});

test("a selected frame hidden in a fold still leaves exactly one tab stop", async ({ page }) => {
  await openFromThreads(page);
  await page.evaluate(() => (window.location.hash = "#/threads/40/frame/3"));
  // The hash is handled asynchronously; wait for it to land before the next shortcut.
  await expect(page.getByRole("tab", { name: "Thread 40" })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Control+3");
  const pane = page.getByRole("region", { name: "Call stack" });
  await expect(pane.getByRole("button", { name: /library frames/ }).first()).toBeVisible();
  await expect(pane.locator("button[tabindex='0']")).toHaveCount(1);
});

test("the call stack is one list: arrows move focus, one tab stop, no second stack in the side panel", async ({ page }) => {
  await openFromThreads(page);
  const pane = page.getByRole("region", { name: "Call stack" });
  await expect(pane.getByRole("listitem").first()).toBeVisible();
  await expect(page.getByRole("complementary")).not.toContainText("download-worker-3");
  await expect(page.getByRole("complementary")).not.toContainText("OutOfMemoryError");
  expect(await pane.locator("button[tabindex='0']").count()).toBe(1);
  const find = pane.getByRole("button", { name: /findByCustomer/ });
  await find.focus();
  await page.keyboard.press("ArrowDown");
  await expect(pane.getByRole("button", { name: /OrderService ?\.history/ })).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(find).toBeFocused();
});

test("a long frame name stays inside its row, method in full", async ({ page }) => {
  await openFromThreads(page);
  const row = page.getByRole("region", { name: "Call stack" }).getByRole("button", { name: /findByCustomer/ });
  const method = row.locator("[data-col=method]");
  await expect(method).toHaveText(".findByCustomer");
  expect(await method.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
  const [m, r] = [(await method.boundingBox())!, (await row.boundingBox())!];
  expect(m.x + m.width).toBeLessThanOrEqual(r.x + r.width);
});

test("without a source folder the call stack still works and the editor offers to connect one", async ({ page }) => {
  await page.goto("/?mock=nosources");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+3");
  await expect(page.getByRole("region", { name: "Call stack" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Connect the folder that holds this application's source code" })).toBeVisible();
});

test("a class without source says so and keeps the call stack", async ({ page }) => {
  await openFromThreads(page);
  await page.evaluate(() => (window.location.hash = "#/threads/40/frame/3"));
  // The hash is handled asynchronously; wait for it to land before the next shortcut.
  await expect(page.getByRole("tab", { name: "Thread 40" })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Control+3");
  await expect(page.getByText(/not in your source folder/i)).toBeVisible();
  await expect(page.getByRole("region", { name: "Call stack" })).toBeVisible();
});

test("explorer lists files with heap badges and Alt+F12 peeks at the object on the line", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+3");
  const explorer = page.getByRole("complementary").getByRole("list", { name: "Source files" });
  // 7 files under 6 folders, all open; a chain of single folders is one row.
  await expect(explorer.getByRole("listitem")).toHaveCount(13);
  await expect(explorer.getByRole("button", { name: /src\/main\/java\/com\/example\/shop/ })).toHaveAttribute("aria-expanded", "true");
  await expect(explorer.getByRole("listitem").filter({ hasText: "ArchiveDownloader.java" })).toContainText("512.0 MB");
  // Every file: subfolders start closed and open on click.
  await page.getByRole("checkbox", { name: "Only files holding memory" }).uncheck();
  const files = explorer.getByRole("button", { name: /files$/ });
  await expect(files).toHaveAttribute("aria-expanded", "false");
  await expect(explorer.getByText("ArchiveDownloader.java")).toHaveCount(0);
  await files.click();
  await expect(explorer.getByText("ArchiveDownloader.java")).toBeVisible();

  await page.locator(".monaco-editor textarea").first().focus();
  await page.keyboard.press("Alt+F12");
  const peek = page.getByRole("region", { name: "Peek: buffer" });
  await expect(peek).toBeVisible();
  await expect(peek).toContainText(/buf\s*byte\[536,870,912\]\s*512 MB/);
  // Heap-derived names are shown literally, never as markup.
  await expect(peek).toContainText("<b>x</b>\\u202E");
  await expect(peek.locator("b")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(peek).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => !!document.activeElement?.closest(".monaco-editor"))).toBe(true);
  await page.keyboard.press("Alt+F12");
  await expect(peek).toBeVisible();
  await page.locator(".monaco-editor textarea").first().focus();
  await page.keyboard.press("Escape");
  await expect(peek).toHaveCount(0);

  // With no peek open Escape is still Monaco's: it collapses a selection.
  await page.keyboard.press("Control+A");
  await expect(page.locator(".monaco-editor .selected-text").first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".monaco-editor .selected-text")).toHaveCount(0);
});

test("without the new IPC commands the code view still works, with no explorer rows and no peek", async ({ page }) => {
  await page.goto("/?mock=nopeek");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+3");
  await expect(page.getByRole("region", { name: "Call stack" })).toBeVisible();
  await expect(page.getByRole("list", { name: "Source files" }).getByRole("listitem")).toHaveCount(0);
  await page.locator(".monaco-editor textarea").first().focus();
  await page.keyboard.press("Alt+F12");
  await expect(page.getByRole("region", { name: /^Peek/ })).toHaveCount(0);
});

test("a real backend failure is reported in the explorer and the peek, not hidden", async ({ page }) => {
  await page.goto("/?mock=fail");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+3");
  await expect(page.getByText("Could not list the source files.")).toBeVisible();
  await expect(page.getByText("Heap badges need a newer engine.")).toHaveCount(0);
  await page.locator(".monaco-editor textarea").first().focus();
  await page.keyboard.press("Alt+F12");
  await expect(page.getByRole("region", { name: "Peek: buffer" })).toContainText("Could not load this object.");
});

test("a class opened from search lands on its declaration line with its confidence", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("ArchiveDownloader");
  await page.getByRole("dialog", { name: "Command palette" }).getByRole("option").first().click();
  await expect(page.getByText(/ArchiveDownloader\.java · exact/)).toBeVisible();
  await expect(page.locator(".monaco-editor .line-numbers.active-line-number")).toHaveText("12");
});

test("an unresolved class says why, never shows a wrong file", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.evaluate(() => (window.location.hash = "#/code/java.util.HashMap"));
  await page.keyboard.press("Control+3");
  // Said once: the class (in the header), then why. Never "No source for X: no source for X".
  // A JDK class is part of the Java runtime, not generated code.
  await expect(page.getByText("Part of the Java runtime, so it is not in your source folder.")).toBeVisible();
  await expect(page.getByText(/No source for/)).toHaveCount(0);
  await expect(page.locator(".monaco-editor")).toHaveCount(0);
});

test("peek field goes to its declaration (DEF-001)", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.evaluate(() => (window.location.hash = "#/code/com.example.shop.files.ArchiveDownloader:90"));
  await page.keyboard.press("Control+3");
  await page.locator(".monaco-editor textarea").first().focus();
  await page.keyboard.press("Alt+F12");
  await page.getByRole("region", { name: "Peek: child" }).getByRole("button", { name: "buf" }).click();
  await expect(page.getByText(/BaseDownloader\.java · exact/)).toBeVisible();
  await expect(page.locator(".monaco-editor .line-numbers.active-line-number")).toHaveText("4");
});

const openAt = async (page: Page, line: number) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.evaluate((l) => (window.location.hash = `#/code/com.example.shop.files.ArchiveDownloader:${l}`), line);
  await page.keyboard.press("Control+3");
  await expect(page.locator(".monaco-editor .line-numbers.active-line-number")).toHaveText(String(line));
  // Monaco only asks for definitions on a word, so click into the line's code rather than relying on column 1.
  const box = (await page.locator(".monaco-editor .current-line").first().boundingBox())!;
  await page.mouse.click(box.x + 150, box.y + box.height / 2);
};

test("F12 on a field use jumps to its superclass declaration", async ({ page }) => {
  await openAt(page, 90);
  await page.keyboard.press("F12");
  await expect(page.getByText(/BaseDownloader\.java · exact/)).toBeVisible();
  await expect(page.locator(".monaco-editor .line-numbers.active-line-number")).toHaveText("4");
});

test("go to definition with several candidates lists them with labels", async ({ page }) => {
  await openAt(page, 88);
  await page.keyboard.press("F12");
  const list = page.getByRole("region", { name: "Definitions" });
  await expect(list.getByRole("button", { name: /·/ })).toHaveCount(2);
  await expect(list.getByRole("button", { name: /·/ }).first()).toContainText("possible");
  await list.getByRole("button", { name: /·/ }).last().focus();
  await page.keyboard.press("Enter");
  await expect(page.getByText(/BaseDownloader\.java · exact/)).toBeVisible();
  await openAt(page, 88);
  await page.keyboard.press("F12");
  await expect(list).toBeVisible();
  await list.getByRole("button", { name: /·/ }).first().focus();
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
});

test("Shift+F12 lists references with confidence", async ({ page }) => {
  await openAt(page, 88);
  await page.keyboard.press("Shift+F12");
  const list = page.getByRole("region", { name: "References" });
  await expect(list.getByRole("button", { name: /·/ }).first()).toContainText("exact");
  // A hit opens its own file (here under src/test), not whatever file the class rule picks.
  await list.getByRole("button", { name: /ArchiveDownloaderTest\.java/ }).click();
  await expect(page.getByText(/src\/test\/java\/com\/example\/shop\/files\/ArchiveDownloaderTest\.java · exact/)).toBeVisible();
  await expect(page.locator(".monaco-editor .line-numbers.active-line-number")).toHaveText("4");
});

test("call stack rows are one line each, stay inside the column, and the column can be widened", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await openFromThreads(page);
  const stack = page.getByRole("region", { name: "Call stack" });
  await expect(stack.locator(".cs-line").first()).toBeVisible();
  // Nothing draws past its row; a long name ends in an ellipsis and is in full in the row's tooltip.
  const spill = await stack.locator(".frame-row").evaluateAll((els) => els.filter((e) => e.scrollWidth > e.clientWidth + 1).length);
  expect(spill).toBe(0);
  const row = stack.getByRole("button", { name: /findByCustomer/ });
  await expect(row.locator(".cs-name")).toHaveAttribute("title", /\.findByCustomer/);
  const before = (await stack.boundingBox())!.width;
  const sep = page.getByRole("separator", { name: "Resize the call stack" });
  await sep.focus();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  expect((await stack.boundingBox())!.width).toBeGreaterThan(before);
});

test("the Code screen says which classes of your code your folders hold, and why one is missing", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+3");
  const cov = page.getByRole("region", { name: "Your code in your source folders" });
  await expect(cov).toContainText("Your code on the stacks: 3 classes, 2 found");
  await expect(cov.getByRole("list", { name: "Not found in your source folders" })).toContainText("No file named LegacyImport.java in your source folders.");
  await cov.getByRole("button", { name: "Add another source folder" }).click();
  await expect(cov.getByRole("button", { name: "Add another source folder" })).toHaveAttribute("aria-expanded", "true");
});
