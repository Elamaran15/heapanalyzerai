// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { FindingReport } from "../../ipc/types";

const finding = (id: string, evidence: unknown[]) => ({
  id, detector: "suspect", severity: "critical", title_plain: "x", title_expert: "x",
  evidence, retained_bytes: 1024, fix: { summary: "", steps: [], before: "", after: "" }, confidence: "low", confidence_why: "x",
});
const report = {
  findings: [
    finding("static", [{ kind: "field", class_name: "com.example.CatalogCache$Holder", field: "ENTRIES", is_static: true }]),
    finding("objects", [{ kind: "object", id: 16, class_name: "byte[]", retained_bytes: 1024 }]),
  ],
  runs: [],
} as unknown as FindingReport;
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: { findings: async () => report, aiState: async () => null, aiConnections: async () => ({ active: null, connections: [] }), aiStatus: async () => null },
}));
const { FindingDetail } = await import("./FindingDetail");
afterEach(cleanup);

const show = (id: string, onSource = vi.fn()) => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <FindingDetail dump="d" id={id} heapBytes={2048} go={() => {}} onFrame={() => {}} onThread={() => {}} onClass={() => {}} onBacktrace={() => {}} onSource={onSource} />
    </QueryClientProvider>,
  );
  return onSource;
};

test("a finding held by a field opens the source file that declares it", async () => {
  const onSource = show("static");
  fireEvent.click(await screen.findByRole("tab", { name: "Code" }));
  fireEvent.click(screen.getByRole("button", { name: "Show in Code: com.example.CatalogCache$Holder.ENTRIES" }));
  // Nested classes live in the outer class's file.
  expect(onSource).toHaveBeenCalledWith("com.example.CatalogCache");
});

test("a finding with no code location says why", async () => {
  show("objects");
  fireEvent.click(await screen.findByRole("tab", { name: "Code" }));
  expect(screen.getByRole("tabpanel", { name: "Code" }).textContent).toBe(
    "This finding has no code location: it points at objects, not at a line or field in your code. Use Retention to see what holds them.",
  );
});
