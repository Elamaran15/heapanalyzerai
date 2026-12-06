import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

test.beforeEach(({ page }) => {
  page.on("pageerror", (e) => {
    throw e;
  });
});
const BIG = "512.0 MB of data was read fully into memory at once";
const RUN = "Run AI analysis on the heap dump";
const allowNetwork = async (page: Page) => {
  await page.getByRole("contentinfo").getByRole("button", { name: "Offline: offline mode is on. Change" }).click();
  await page.getByRole("dialog", { name: "Allow network use?" }).getByRole("button", { name: "Allow network" }).click();
};
const story = async (page: Page) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /ran out of memory (in|while)/ })).toBeVisible();
};
// The mock, like a developer's laptop, has Claude Code installed and signed in: one click uses it.
const openAi = async (page: Page) => {
  await story(page);
  // Cloud AI needs the network, as in the real app: allow it from the status bar first.
  await allowNetwork(page);
  await page.getByRole("button", { name: "AI assistant", exact: true }).click();
  const region = page.getByRole("region", { name: "AI assistant" });
  await region.getByRole("button", { name: "Use Claude Code" }).click();
  return region;
};
const connectAnthropic = async (page: Page) => {
  const region = await openAi(page);
  await region.getByRole("button", { name: "Other ways to connect" }).first().click();
  await region.getByRole("radio", { name: /^An API key/ }).check({ force: true });
  await page.getByRole("form", { name: "New AI connection" }).getByLabel("API key").fill("test-key");
  await page.getByRole("button", { name: "Connect" }).click();
  await expect(region.getByRole("button", { name: RUN })).toBeVisible();
  return region;
};

test("Claude Code on this computer is offered; one click uses its own sign-in, then one centred action", async ({ page }) => {
  await story(page);
  await allowNetwork(page);
  await page.getByRole("button", { name: "AI assistant", exact: true }).click();
  const offer = page.getByRole("region", { name: "AI assistant" });
  await expect(offer.getByRole("heading", { name: "Claude Code is on this computer" })).toBeVisible();
  await expect(offer).toContainText("Nothing is sent until you choose to.");
  await offer.getByRole("button", { name: "Use Claude Code" }).click();
  const region = offer;
  await expect(region.getByRole("heading", { name: "Analyse this heap dump with AI" })).toBeVisible();
  await expect(region.getByRole("button", { name: RUN })).toBeVisible();
  await expect(region).toContainText("Using your Claude Code sign-in, no keys needed");
  await expect(region.getByRole("group", { name: "How do you want to connect?" })).toHaveCount(0);
  await expect(page.locator('input[type="password"]')).toHaveCount(0);
  const axe = await new AxeBuilder({ page }).include(".ai-panel").analyze();
  expect(axe.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id)).toEqual([]);
});

test("offline at first: one button allows the network, then the run button is there", async ({ page }) => {
  await story(page);
  await page.getByRole("button", { name: "AI assistant", exact: true }).click();
  const region = page.getByRole("region", { name: "AI assistant" });
  await region.getByRole("button", { name: "Use Claude Code" }).click();
  await expect(region.getByRole("heading", { name: "AI needs network access" })).toBeVisible();
  await region.getByRole("button", { name: "Allow network" }).click();
  await expect(region.getByRole("button", { name: RUN })).toBeVisible();
});

test("other ways to connect keep the three choices", async ({ page }) => {
  const region = await openAi(page);
  await region.getByRole("button", { name: "Other ways to connect" }).first().click();
  const ways = region.getByRole("group", { name: "How do you want to connect?" });
  await expect(ways.getByRole("radio")).toHaveCount(3);
  await region.getByRole("radio", { name: /^A model on this computer/ }).check({ force: true });
  await expect(region.getByRole("form", { name: "New AI connection" }).getByLabel("Address")).toHaveValue("http://localhost:11434/v1");
  await region.getByRole("button", { name: "Cancel" }).click();
  await expect(region.getByRole("button", { name: RUN })).toBeVisible();
});

test("the full analysis shows its steps, opens the report in its own tab, and downloads it", async ({ page }) => {
  const region = await openAi(page);
  await region.getByRole("button", { name: RUN }).click();
  const dialog = page.getByRole("dialog", { name: /Send data to/ });
  await dialog.getByRole("button", { name: "View evidence sent" }).click();
  await expect(dialog.locator("pre")).toContainText('"task": "analysis"');
  await dialog.getByRole("button", { name: "Send" }).click();
  await expect(page.getByText("AI analysis in progress")).toBeVisible();
  // Done: the report opens in its own tab.
  await expect(page.getByRole("tab", { name: "AI report" })).toHaveAttribute("aria-selected", "true");
  const report = page.getByRole("article", { name: "AI report" });
  await expect(report.getByRole("navigation", { name: "Issues" })).toContainText("ArchiveDownloader.readFully");
  await expect(report).toContainText("Tokens used: 48,210 sent, 6,904 received.");
  const issue = report.getByRole("article").first();
  for (const h of ["Where it occurs", "Why it occurs", "Code flow", "How to fix"]) await expect(issue.getByRole("heading", { name: h })).toBeVisible();
  // Heap and AI text is text: no markup from the title.
  await expect(issue.locator("b, strong:has-text('one')")).toHaveCount(0);
  await report.getByRole("button", { name: "Markdown" }).click();
  await expect(report.getByLabel("Markdown report")).toContainText("### How to fix");
  await report.getByRole("button", { name: "Download .md" }).click();
  await expect(report).toContainText("Saved heap-ai-analysis.md");
  await report.getByRole("button", { name: "Report" }).click();
  await report.getByRole("article").first().getByRole("button", { name: /ArchiveDownloader\.java:88/ }).first().click();
  await expect(page.getByRole("tab", { name: /Code/ })).toHaveAttribute("aria-selected", "true");
  // Back on the AI screen the card offers the report again.
  await page.getByRole("button", { name: "AI assistant", exact: true }).click();
  await expect(region.getByRole("heading", { name: "AI report ready" })).toBeVisible();
  await expect(region.getByRole("button", { name: "Open AI report" })).toBeVisible();
});

test("rate each finding: the egress dialog, then the Findings screen shows the ratings; consent remembered", async ({ page }) => {
  const region = await connectAnthropic(page);
  await region.getByRole("button", { name: "Rate each finding with AI" }).click();
  const dialog = page.getByRole("dialog", { name: "Send data to api.anthropic.com?" });
  await expect(dialog).toContainText("claude-opus-5-5");
  await expect(dialog).toContainText("4 findings");
  await dialog.getByRole("button", { name: "View evidence sent" }).click();
  await expect(dialog.locator("pre")).toContainText('"task": "assess"');
  await dialog.getByLabel("Don't ask again for this dump at this level").check();
  await dialog.getByRole("button", { name: "Send" }).click();
  await expect(page.getByRole("tab", { name: "Findings" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("row", { name: new RegExp(BIG) })).toContainText("AI: likely real");
  await expect(page.getByRole("row", { name: /ArchiveCache/ })).toContainText("Suggested by AI · confirmed by the engine");
  const axe = await new AxeBuilder({ page }).analyze();
  expect(axe.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // Same dump, same level, consent remembered: rating again sends with no dialog.
  await page.getByRole("button", { name: "AI assistant", exact: true }).click();
  await region.getByRole("button", { name: "Rate each finding with AI" }).click();
  await expect(page.getByRole("tab", { name: "Findings" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("Full values to a remote provider needs the typed name; Escape cancels", async ({ page }) => {
  const region = await connectAnthropic(page);
  await region.getByRole("button", { name: RUN }).click();
  const dialog = page.getByRole("dialog", { name: /Send data to/ });
  await dialog.getByLabel("What to send").selectOption("full");
  await expect(dialog.getByRole("button", { name: "Send" })).toBeDisabled();
  await dialog.getByLabel("Type api.anthropic.com to confirm").fill("api.anthropic.com");
  await expect(dialog.getByRole("button", { name: "Send" })).toBeEnabled();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(region.getByRole("button", { name: RUN })).toBeVisible();
});

test("ask a question about a finding, see a cited answer, then delete the history", async ({ page }) => {
  const region = await connectAnthropic(page);
  await region.getByRole("button", { name: "+ Add finding" }).click();
  await region.getByLabel("Add finding").selectOption({ label: BIG });
  await expect(region.getByRole("list", { name: "Findings in the question" })).toContainText(BIG);
  await region.getByLabel("Your question", { exact: true }).fill("Why did the download run out of memory?");
  await region.getByRole("button", { name: "Ask" }).click();
  const dialog = page.getByRole("dialog", { name: "Send data to api.anthropic.com?" });
  await dialog.getByRole("button", { name: "View evidence sent" }).click();
  await expect(dialog.locator("pre")).toContainText('"task": "chat"');
  await dialog.getByRole("button", { name: "Send" }).click();
  await expect(region.getByText(/Receiving… \d+ characters/)).toBeVisible();
  const history = region.getByRole("list", { name: "Chat history" });
  await expect(history).toContainText("Why did the download run out of memory?");
  await expect(history).toContainText("512.0 MB");
  await expect(history).toContainText("AI-generated · Anthropic API · claude-opus-5-5");
  await expect(history.locator("a, img")).toHaveCount(0);
  await expect(region.getByLabel("Your question", { exact: true })).toHaveValue("");
  await history.getByRole("button", { name: "0x7f01b8" }).first().click();
  await expect(page.getByRole("region", { name: "AI assistant" })).toHaveCount(0);

  await page.getByRole("button", { name: "AI assistant", exact: true }).click();
  await region.getByRole("button", { name: "Delete chat history" }).click();
  await page.getByRole("dialog", { name: "Delete chat history?" }).getByRole("button", { name: "Delete" }).click();
  await expect(region.getByRole("list", { name: "Chat history" })).toHaveCount(0);
});

test("write an AI summary under the story", async ({ page }) => {
  await connectAnthropic(page);
  await page.keyboard.press("Control+1");
  const summary = page.getByRole("region", { name: "AI summary" });
  await summary.getByRole("button", { name: "Write an AI summary" }).click();
  await page.getByRole("dialog", { name: /Send data to/ }).getByRole("button", { name: "Send" }).click();
  await expect(summary).toContainText("download-worker-3");
  await expect(summary).toContainText("AI-generated · Anthropic API");
  await expect(summary.locator("a, img")).toHaveCount(0);
  await expect(summary.getByRole("button", { name: "Rewrite" })).toBeVisible();
});
