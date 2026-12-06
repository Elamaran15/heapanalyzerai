import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { FrameView, Origin, ThreadStack } from "../../ipc/types";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { CallTree } from "./CallTree";

const f = (class_name: string, method: string, line: number | null, origin: Origin, locals: number[] = []): FrameView => ({
  class_name, method, source_file: null, line, native: false, locals, origin, retained_bytes: null,
  locals_detail: locals.map((object_id) => ({ object_id, class_name: "byte[]", shallow_bytes: 16, retained_bytes: null, largest_reachable: null, preview: null })),
});
// Newest first, as the engine returns it, with the folds the engine reports. Index 5 is readFully.
const stack: ThreadStack = {
  frames: [
    f("java.lang.OutOfMemoryError", "<init>", 48, "jdk"),
    f("java.util.Arrays", "copyOf", 3537, "jdk"),
    f("java.io.ByteArrayOutputStream", "write", 130, "jdk"),
    f("java.io.InputStream", "transferTo", 796, "jdk"),
    f("java.io.InputStream", "transferTo", 790, "jdk"),
    f("com.example.shop.files.ArchiveDownloader", "readFully", 88, "app", [0x7f01a0, 0x7f01b8]),
    f("com.example.shop.files.ExportJob", "run", 42, "app"),
    f("java.util.concurrent.ThreadPoolExecutor", "runWorker", 1144, "jdk"),
    f("java.lang.Thread", "run", 1583, "jdk"),
  ],
  folds: [
    { start: 1, end: 4, label: "JDK stream copy" },
    { start: 7, end: 8, label: "Thread pool" },
  ],
};

// jsdom has no layout; give the virtualiser a viewport so it renders rows.
beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, value: 600 });
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, value: 600 });
});
afterEach(cleanup);

const setup = (onOpenFrame = vi.fn()) => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <CallTree name="download-worker-3" stack={stack} order="entry" onOpenFrame={onOpenFrame} />
    </QueryClientProvider>,
  );
  return { onOpenFrame, tree: screen.getByRole("tree") };
};

describe("CallTree", () => {
  it("every frame name carries its full text as a tooltip, since long names are cut", () => {
    setup();
    const names = [...document.querySelectorAll<HTMLElement>(".th-name")];
    expect(names.length).toBeGreaterThan(0);
    for (const n of names) expect(n.title).toBe(n.textContent);
  });

  it("has exactly one tab stop", () => {
    setup();
    expect(document.querySelectorAll('[role=treeitem][tabindex="0"]')).toHaveLength(1);
  });

  it("moves focus row by row with the arrow keys", () => {
    const { tree } = setup();
    const items = () => screen.getAllByRole("treeitem");
    items()[0].focus();
    fireEvent.keyDown(items()[0], { key: "ArrowDown" });
    expect(document.activeElement).toBe(items()[1]);
    fireEvent.keyDown(items()[1], { key: "ArrowUp" });
    expect(document.activeElement).toBe(items()[0]);
    fireEvent.keyDown(items()[0], { key: "End" });
    expect(document.activeElement).toBe(items().at(-1));
    expect(tree.querySelectorAll('[role=treeitem][tabindex="0"]')).toHaveLength(1);
  });

  it("ArrowRight opens a fold and ArrowLeft closes it", () => {
    setup();
    const fold = screen.getAllByRole("treeitem").find((e) => e.hasAttribute("aria-expanded"))!;
    expect(fold.getAttribute("aria-expanded")).toBe("false");
    fold.focus();
    const before = screen.getAllByRole("treeitem").length;
    fireEvent.keyDown(fold, { key: "ArrowRight" });
    expect(screen.getAllByRole("treeitem").length).toBeGreaterThan(before);
    fireEvent.keyDown(document.activeElement!, { key: "ArrowLeft" });
    expect(screen.getAllByRole("treeitem")).toHaveLength(before);
  });

  it("Enter on readFully opens frame 5", () => {
    const { onOpenFrame } = setup();
    const row = screen.getAllByRole("treeitem").find((e) => e.textContent?.includes("readFully"))!;
    row.focus();
    fireEvent.keyDown(row, { key: "Enter" });
    expect(onOpenFrame).toHaveBeenCalledWith(5);
  });

  it("Space toggles locals", () => {
    setup();
    const row = screen.getAllByRole("treeitem").find((e) => e.textContent?.includes("readFully"))!;
    row.focus();
    fireEvent.keyDown(row, { key: " " });
    expect(screen.getByRole("table")).toBeTruthy();
  });
  it("arriving at a frame inside a collapsed group opens the group and focuses that frame", () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <CallTree name="download-worker-3" stack={stack} order="entry" onOpenFrame={vi.fn()} initialOpen={8} />
      </QueryClientProvider>,
    );
    const row = screen.getByText(/Thread\.run$/).closest("[role=treeitem]")!;
    expect(row.getAttribute("tabindex")).toBe("0");
  });
});
