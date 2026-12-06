import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { FrameDetail, FrameView, ThreadStack } from "../../ipc/types";

const frame = (method: string, line: number, locals: number[], retained: number | null): FrameView => ({
  class_name: "com.example.shop.Helper", method, source_file: "Helper.java", line, native: false, locals, origin: "app", retained_bytes: retained,
  locals_detail: locals.map((object_id) => ({ object_id, class_name: "java.util.HashMap", shallow_bytes: 48, retained_bytes: 4096, largest_reachable: null, preview: null })),
});
const stack: ThreadStack = { frames: [frame("fetchAssets", 778, [0x10], 4096), frame("handleEvents", 204, [], null)], folds: [] };

const details: Record<number, FrameDetail> = {
  0: { names: ["assets"], is_static: false, code: { path: "src/Helper.java", first_line: 775, lines: ["a", "b", "for (Asset a : page) {", "    assets.put(a.id(), a);", "}", "c", "d"], at: 778, stale: false }, no_source: null },
  1: { names: [], is_static: null, code: null, no_source: "Not in your source folder: a library, or code generated at build time." },
};
const frameDetail = vi.fn(async (_serial: number, i: number) => details[i]);
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: { frameDetail: (s: number, i: number) => frameDetail(s, i), objectSummary: async () => [], objectFields: async () => ({ fields: [], total: 0 }), objectEntries: async () => null, retainedSizes: async () => [] },
}));
const { CallTree } = await import("./CallTree");

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, value: 600 });
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, value: 600 });
});
afterEach(cleanup);

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <CallTree name="main" stack={stack} order="newest" dump="d" serial={1} onOpenFrame={() => {}} />
    </QueryClientProvider>,
  );
const open = (method: string) => fireEvent.click(screen.getByText(new RegExp(`\\.${method}$`)).closest("[role=treeitem]")!);

describe("CallTree as a backtrace", () => {
  it("a frame row shows what the frame keeps alive", () => {
    show();
    expect(screen.getByText(/\.fetchAssets$/).closest("[role=treeitem]")!.textContent).toContain("Kept alive 4.0 KB");
  });

  it("opening a frame shows its code with the stopped-at line marked", async () => {
    show();
    open("fetchAssets");
    const at = await screen.findByText("assets.put(a.id(), a);");
    expect(at.closest(".th-code-line")!.classList.contains("at")).toBe(true);
    expect(screen.getByText("778")).toBeTruthy();
  });

  it("names the frame's variables from the source", async () => {
    show();
    open("fetchAssets");
    expect(await screen.findByText("assets =")).toBeTruthy();
    expect(screen.getByText(/Numbers and flags held directly by a method are not in heap dumps/)).toBeTruthy();
  });

  it("a frame without a local is still expandable, and says once why there is no code", async () => {
    show();
    open("handleEvents");
    expect(await screen.findAllByText(/Not in your source folder/)).toHaveLength(1);
  });
});
