import { cleanup, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import type { ThreadOverview } from "../../ipc/types";

const row = (retained_bytes: number | null): ThreadOverview => ({
  serial: 1, name: "worker", object_id: 1, state: null, daemon: null, pool_key: "worker", stack_hash: "h",
  activity: { kind: "unknown", rule_id: "no-rule", frame_index: null },
  summary: "s", plain_summary: "s", frame_count: 0, app_frame_count: 0, locals_count: 0, first_app_frame: null,
  is_crash: false, strip: [], retained_bytes, waiting_on: null, waiters: 0, deadlocked: false,
});

// jsdom has no layout, so the virtual list would render nothing: draw every row.
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getTotalSize: () => count * 36,
    getVirtualItems: () => Array.from({ length: count }, (_, index) => ({ index, start: index * 36, key: index })),
    measureElement: () => {},
    scrollToIndex: () => {},
  }),
}));

let ready = false;
let release: () => void = () => {};
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: {
    // Retention is built by the findings call, so sizes appear only after it.
    threadOverview: vi.fn(async () => [row(ready ? 2048 : null)]),
    findings: vi.fn(
      () =>
        new Promise((res) => {
          release = () => {
            ready = true;
            res({ findings: [], runs: [] });
          };
        }),
    ),
  },
}));
const { ThreadsView } = await import("./ThreadsView");
afterEach(cleanup);

it("ThreadsView fills memory after findings load", async () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ThreadsView dump="d" onOpenFrame={() => {}} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("worker")).toBeTruthy();
  expect(document.querySelector(".th-meta")!.textContent).not.toContain("kept alive");
  release();
  expect(await screen.findByText(/2\.0 KB kept alive/)).toBeTruthy();
});
