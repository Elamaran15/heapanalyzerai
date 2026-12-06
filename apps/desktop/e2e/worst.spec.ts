import { expect, test } from "@playwright/test";
import { scanBreaks } from "./scan";

// Realistic worst-case data (src/dev/worst.ts) at a common laptop size.
test.use({ viewport: { width: 1366, height: 768 } });

const VIEWS: [string, string][] = [
  ["1", "Incident story"],
  ["2", "Threads"],
  ["3", "Code"],
  ["4", "Memory"],
  ["5", "Findings"],
];


for (const [key, name] of VIEWS) {
  test(`worst-case data: ${name} has no spill and no tiled selects`, async ({ page }) => {
    await page.goto("/?mock=worst");
    await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
    await page.keyboard.press(`Control+${key}`);
    await expect(page.getByRole("tab", { name })).toHaveAttribute("aria-selected", "true");
    const found = await scanBreaks(page);
    expect(found.tiledSelect).toEqual([]);
    expect(found.spill).toEqual([]);
  });
}

test("the side panel and call stack name their thread with its serial", async ({ page }) => {
  await page.goto("/?mock=worst");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Crash thread: main #1" })).toBeVisible();
  await page.keyboard.press("Control+3");
  await expect(page.getByRole("heading", { name: "Call stack · main #1" })).toBeVisible();
});

test("the code view lists the selected frame's values and expands them", async ({ page }) => {
  await page.goto("/?mock=worst");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+3");
  await page.getByRole("region", { name: "Call stack" }).getByRole("button", { name: /processShipments/ }).click();
  const values = page.getByRole("region", { name: "Values in this frame" });
  await expect(values.getByRole("button", { name: /^Expand / })).toHaveCount(5);
  await values.getByRole("button", { name: "Expand DispatchContext" }).click();
  await expect(values).toContainText("sourceQueue");
});

test("worst-case values: expanded trees, the inspector and a narrow side panel do not spill", async ({ page }) => {
  await page.goto("/?mock=worst");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  // Side panel at its narrowest open width (one more step would collapse it).
  const sep = page.getByRole("separator");
  await sep.focus();
  for (let i = 0; i < 20 && Number(await sep.getAttribute("aria-valuenow")) > 12; i++) await page.keyboard.press("ArrowLeft");
  await expect(page.locator(".shell-side")).toBeVisible();
  // Code view: expand a frame's value three levels deep (context → pending list → its array).
  await page.keyboard.press("Control+3");
  await page.getByRole("region", { name: "Call stack" }).getByRole("button", { name: /processShipments/ }).click();
  const values = page.getByRole("region", { name: "Values in this frame" });
  await values.getByRole("button", { name: "Expand DispatchContext" }).click();
  await values.getByRole("button", { name: "Expand pendingShipments" }).first().click();
  // A list opens as its elements; its raw fields lead one level deeper, to the backing array.
  await values.getByRole("button", { name: "Raw fields" }).first().click();
  await values.getByRole("button", { name: "Expand elementData" }).first().click();
  expect((await scanBreaks(page)).spill).toEqual([]);
  // Inspector: drill from the list into its array, then Back.
  const drawer = page.getByRole("complementary", { name: "Object inspector" });
  await values.getByRole("button", { name: "Inspect pendingShipments" }).first().click();
  await expect(drawer).toContainText("ArrayList");
  await drawer.getByRole("button", { name: "Raw fields" }).click();
  await drawer.getByRole("button", { name: "Inspect elementData" }).click();
  await expect(drawer).toContainText("Object[]");
  await drawer.getByRole("button", { name: "Back" }).click();
  await expect(drawer).toContainText("5 elements");
  expect((await scanBreaks(page)).spill).toEqual([]);
});

test("the frame's line in the editor ends with what the frame holds", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+3");
  await expect(page.locator(".monaco-editor .view-lines")).toContainText("← holds");
});

test("the locals expand button fits inside its cell", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+2");
  await page.getByRole("treeitem", { name: /readFully/ }).click();
  const overflow = await page.evaluate(() => {
    const td = document.querySelector<HTMLElement>(".th-locals tbody td")!;
    const b = td.querySelector("button")!.getBoundingClientRect();
    return Math.round(b.right - (td.getBoundingClientRect().right - parseFloat(getComputedStyle(td).paddingRight)));
  });
  expect(overflow).toBeLessThanOrEqual(0);
});

test("a collapsed side panel comes back from the activity bar", async ({ page }) => {
  await page.goto("/?mock=worst");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+b");
  await page.getByRole("button", { name: "Show side panel" }).click();
  await expect(page.getByRole("button", { name: "Hide side panel" })).toBeVisible();
  await expect(page.locator(".shell-side")).toBeVisible();
});

test("a map and a list inside a value open as their contents, not their raw fields", async ({ page }) => {
  await page.goto("/?mock=worst");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await page.keyboard.press("Control+3");
  await page.getByRole("region", { name: "Call stack" }).getByRole("button", { name: /processShipments/ }).click();
  const values = page.getByRole("region", { name: "Values in this frame" });
  await values.getByRole("button", { name: "Expand DispatchContext" }).click();
  await values.getByRole("button", { name: "Expand shipmentIdToShipment" }).first().click();
  await expect(values).toContainText("1,284 entries");
  await expect(values).toContainText('"SHP-2026-000000"');
  await expect(values).not.toContainText("HashMap$Node[]");
  await values.getByRole("button", { name: "Expand events" }).first().click();
  await expect(values).toContainText("1 elements");
  await expect(values).toContainText('"example-dispatch-events-test-region-1-partition-0003"');
});
