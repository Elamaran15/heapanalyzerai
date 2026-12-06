import { expect, test } from "@playwright/test";

test("welcome shows the drop zone and capture commands; opening shows stages and an early signal", async ({ page }) => {
  await page.goto("/?mock=empty");
  await expect(page.getByTestId("drop-zone")).toBeVisible();
  await expect(page.getByText("jcmd <pid> GC.heap_dump")).toBeVisible();
  await page.getByRole("main").getByRole("button", { name: "Open heap dump" }).click();
  const status = page.getByRole("status", { name: "Opening heap dump" });
  await expect(status).toContainText("Reading dump");
  await expect(status).toContainText("Indexing objects");
  await expect(status).toContainText("An OutOfMemoryError was being built on download-worker-3");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
  await expect(page.getByLabel("Dump details")).toContainText("xs-download-oom.hprof");
});

test("a failing open shows an actionable, dismissable error", async ({ page }) => {
  await page.goto("/?mock=openfail");
  await page.getByRole("main").getByRole("button", { name: "Open heap dump" }).click();
  const alert = page.getByRole("alert");
  await expect(alert).toContainText("IBM Portable Heap Dump");
  await expect(alert.getByRole("button", { name: "Try another file" })).toBeVisible();
  await expect(alert.getByRole("button", { name: "Copy details" })).toBeVisible();
  await alert.getByRole("button", { name: "Dismiss error" }).click();
  await expect(alert).toHaveCount(0);
  await expect(page.getByTestId("drop-zone")).toBeVisible();
});

test("opening shows determinate progress and Cancel returns to Welcome", async ({ page }) => {
  await page.goto("/?mock=empty");
  await page.getByRole("main").getByRole("button", { name: "Open heap dump" }).click();
  await expect(page.getByRole("progressbar")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByTestId("drop-zone")).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("RAM refusal shows exact guidance", async ({ page }) => {
  await page.goto("/?mock=toobig");
  await page.getByRole("main").getByRole("button", { name: "Open heap dump" }).click();
  const alert = page.getByRole("alert");
  await expect(alert).toContainText("Not enough memory for this dump");
  await expect(alert).toContainText("heapai analyze");
});

test("PHD dump shows clear guidance", async ({ page }) => {
  await page.goto("/?mock=openfail");
  await page.getByRole("main").getByRole("button", { name: "Open heap dump" }).click();
  await expect(page.getByRole("alert")).toContainText("not HPROF");
});
