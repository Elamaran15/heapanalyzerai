// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import type { FrameView } from "../../ipc/types";

const frame: FrameView = {
  class_name: "com.example.leaks.LeakLab", method: "holdRows", source_file: "LeakLab.java", line: 192, native: false, locals: [0x10], origin: "app", retained_bytes: 5_557_452,
  locals_detail: [{ object_id: 0x10, class_name: "com.example.InvoiceQuery", shallow_bytes: 24, retained_bytes: 5_557_452, largest_reachable: null, preview: null }],
};
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: {
    frameDetail: async () => ({ names: ["dao"], is_static: true, code: null, no_source: null }),
    objectSummary: async () => [], objectFields: async () => ({ fields: [], total: 0 }), objectEntries: async () => null, retainedSizes: async () => [],
  },
}));
const { FrameValues } = await import("./FrameValues");
afterEach(cleanup);

it("names each value from your source and says what it keeps alive", async () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <FrameValues dump="d" frame={frame} serial={1} index={2} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("dao =")).toBeTruthy();
  expect(screen.getByText("5.3 MB")).toBeTruthy();
});
