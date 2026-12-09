// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { useBackgroundLoad } from "../state/background";

// A search that has not answered yet: after a cached reopen it waits for the full heap.
vi.mock("../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../ipc/api")>()),
  api: { ...(await orig<typeof import("../ipc/api")>()).api, search: () => new Promise(() => {}) },
}));
// cmdk measures its list; jsdom has neither of these.
globalThis.ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} } as never;
Element.prototype.scrollIntoView ??= () => {};
const { CommandPalette, openPalette } = await import("./CommandPalette");

afterEach(() => {
  cleanup();
  useBackgroundLoad.getState().set(null);
});

test("a search still running is not reported as no matches", async () => {
  useBackgroundLoad.getState().set({ stage: "background", done: 3, total: 10 });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <CommandPalette dump="d.hprof" onHit={() => {}} />
    </QueryClientProvider>,
  );
  act(() => openPalette());
  fireEvent.change(screen.getByLabelText("Search"), { target: { value: "#Ledger" } });
  await act(() => new Promise((r) => setTimeout(r, 300)));
  expect(screen.queryByText("No matches")).toBeNull();
  expect(screen.getByText("This needs the full heap, which is still loading (30%).")).toBeTruthy();
});
