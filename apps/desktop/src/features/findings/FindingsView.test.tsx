// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AiState, FindingReport } from "../../ipc/types";

const report = {
  findings: [
    { id: "f1", detector: "static-collection", severity: "low", title_plain: "Engine finding", title_expert: "Engine finding", evidence: [], retained_bytes: 1024, fix: { summary: "", steps: [], docs: [] }, confidence: "high", confidence_why: "x" },
  ],
  runs: [{ detector: "static-collection", status: "ok", ms: 1, message: null }],
} as unknown as FindingReport;
const suspect = { kind: "suspect_object", object_id: 0x99 } as const;
const state: AiState = {
  spent_usd: 0, budget_usd: 2, consents: [], assessments: {}, overrides: {}, chat: [], story: null,
  suggestions: [{
    confirmed: { suggestion: suspect, class_name: "com.example.Cache", retained_bytes: 50 * 1048576, instances: null, elements: null },
    why: [], connection: "Anthropic API", model: "claude-opus-5-5", playbook: "oom-1", at: "t",
  }],
  rejected: [{ suggestion: { kind: "suspect_class", class: "com.example.Small" }, reason: "keeps only 2.0 MB alive" }],
};
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: { findings: async () => report, aiState: async () => state },
}));
const { FindingsView } = await import("./FindingsView");

afterEach(cleanup);
const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <FindingsView dump="d" onOpen={() => {}} />
    </QueryClientProvider>,
  );

test("a confirmed AI suggestion shows the badge, the engine's size and where it came from, after the engine's findings", async () => {
  show();
  const badge = await screen.findByText("Suggested by AI · confirmed by the engine");
  const row = badge.closest("tr")!;
  expect(within(row).getByText(/com\.example\.Cache/)).toBeTruthy();
  expect(row.textContent).toContain("50.0 MB");
  expect(row.textContent).toContain("Anthropic API · claude-opus-5-5 · oom-1");
  const rows = [...document.querySelectorAll("tbody tr")];
  expect(rows.indexOf(row)).toBeGreaterThan(rows.findIndex((r) => r.textContent!.includes("Engine finding")));
});

test("rejected AI suggestions are listed collapsed, each with the engine's reason", async () => {
  show();
  const summary = await screen.findByText("AI suggestions the engine rejected (1)");
  const details = summary.closest("details")!;
  expect(details.open).toBe(false);
  expect(details.textContent).toContain("com.example.Small");
  expect(details.textContent).toContain("keeps only 2.0 MB alive");
});

test("no AI confidence number appears in the findings list, only the engine's word", async () => {
  const { container } = show();
  await screen.findByText("Suggested by AI · confirmed by the engine");
  expect(container.textContent).not.toMatch(/confidence\W*[0-9]|[0-9]\s*%\s*confiden/i);
});

test("shows confidence as text in its own column", async () => {
  show();
  const link = await screen.findByRole("button", { name: "Engine finding" });
  const row = link.closest("tr")!;
  const col = [...document.querySelectorAll("thead th")].findIndex((th) => th.textContent === "Confidence");
  expect(col).toBeGreaterThan(-1);
  expect(row.querySelectorAll("td")[col].textContent).toBe("High");
});
