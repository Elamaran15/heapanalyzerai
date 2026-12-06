// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { FindingReport } from "../../ipc/types";

const frame = { kind: "frame", thread_serial: 1, frame_index: 3, class_name: "com.example.shop.Helper", method: "fetchAssets", line: 778 } as const;
const report = {
  findings: [
    {
      id: "suspect:x", detector: "suspect", severity: "critical", title_plain: "One thread keeps 1.2 GB alive", title_expert: "x",
      evidence: [{ kind: "thread", thread_serial: 1 }, frame], retained_bytes: 1024, fix: { summary: "", steps: [], before: "", after: "" }, confidence: "low", confidence_why: "x",
    },
  ],
  runs: [],
} as unknown as FindingReport;
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: { findings: async () => report, aiState: async () => null, aiConnections: async () => ({ active: null, connections: [] }), aiStatus: async () => null },
}));
const { FindingDetail } = await import("./FindingDetail");
afterEach(cleanup);

test("a finding held by a frame links straight to that frame in the backtrace", async () => {
  const onBacktrace = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <FindingDetail dump="d" id="suspect:x" heapBytes={2048} go={() => {}} onFrame={() => {}} onThread={() => {}} onClass={() => {}} onBacktrace={onBacktrace} onSource={() => {}} />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Show in backtrace: com.example.shop.Helper.fetchAssets:778" }));
  expect(onBacktrace).toHaveBeenCalledWith(frame);
});
