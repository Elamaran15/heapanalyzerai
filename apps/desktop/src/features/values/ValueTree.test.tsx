import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EntryPage, FieldView, ObjectSummary } from "../../ipc/types";

const prim = (name: string, display: string): FieldView => ({ name, type: "int", value: { kind: "primitive", display, ref: null, masked: false, reasons: [], preview: null } });
const ref = (name: string, id: number): FieldView => ({ name, type: "io.x.Node", value: { kind: "ref", display: `@0x${id.toString(16)}`, ref: id, masked: false, reasons: [], preview: null } });
const nul = (name: string): FieldView => ({ name, type: "java.lang.String", value: { kind: "null", display: "null", ref: null, masked: false, reasons: [], preview: null } });

// 1: three fields; 2: a child; 3: refers to itself; 4: 500 fields.
const graph: Record<number, FieldView[]> = {
  1: [prim("count", "3"), nul("label"), ref("child", 2)],
  2: [prim("depth", "1")],
  3: [ref("self", 3)],
  4: Array.from({ length: 500 }, (_, i) => prim(`f${i}`, String(i))),
  // 120 references to distinct objects.
  6: Array.from({ length: 500 }, (_, i) => ref(`r${i}`, 1000 + i)),
  // A reference whose text the engine classified as sensitive.
  5: [{ name: "password", type: "java.lang.String", value: { kind: "ref", display: "@0x9", ref: 9, masked: false, reasons: [], preview: { text: "hunter2", truncated: false, masked: true, reasons: ["password"], untrusted: true } } }],
};
const val = (v: Partial<FieldView["value"]>): FieldView["value"] => ({ kind: "ref", display: "@0x2", ref: 2, masked: false, reasons: [], preview: null, ...v });
// 7: a map with one entry, key a string, value object 2; 8: a map whose key text is hostile markup.
const entries: Record<number, EntryPage> = {
  7: { kind: "map", total: 1, entries: [{ index: 0, key: val({ ref: 11, preview: { text: "k1", truncated: false, masked: false, reasons: [], untrusted: true } }), value: val({}) }] },
  8: { kind: "map", total: 1, entries: [{ index: 0, key: val({ ref: 12, preview: { text: "<b>x</b>", truncated: false, masked: false, reasons: [], untrusted: true } }), value: val({}) }] },
};
graph[7] = [prim("size", "1")];
let retainedReady = true;
const objectEntries = vi.fn(async (id: number) => entries[id] ?? null);
const retainedSizes = vi.fn(async (ids: number[]) => ids.map((id) => ({ id, retained_bytes: retainedReady ? 2048 : null })));
const objectFields = vi.fn(async (id: number, offset: number, limit: number) => ({ fields: (graph[id] ?? []).slice(offset, offset + limit), total: (graph[id] ?? []).length }));
const objectSummary = vi.fn(async (ids: number[]): Promise<ObjectSummary[]> => ids.map((id) => ({ id, class_name: "io.x.Node", kind: "instance", shallow_bytes: 16, length: null, preview: null, first_bytes_hex: null })));
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: {
    objectFields: (...a: [number, number, number]) => objectFields(...a),
    objectEntries: (id: number) => objectEntries(id),
    objectSummary: (ids: number[]) => objectSummary(ids),
    retainedSizes: (ids: number[]) => retainedSizes(ids),
    revealValue: vi.fn(),
  },
}));

const { ValueTree } = await import("./ValueTree");

const show = (id: number) =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ValueTree dump="d" id={id} />
    </QueryClientProvider>,
  );

beforeEach(() => {
  retainedReady = true;
  objectFields.mockClear();
  objectSummary.mockClear();
});
afterEach(cleanup);

describe("ValueTree", () => {
  it("shows one row per field", async () => {
    show(1);
    await screen.findByText("count");
    expect(screen.getAllByRole("row")).toHaveLength(3);
  });

  it("a null field has nothing to expand", async () => {
    show(1);
    const row = (await screen.findByText("label")).closest("[role=row]")!;
    expect(row.querySelector("[aria-expanded]")).toBeNull();
  });

  it("expanding a reference loads its fields once", async () => {
    show(1);
    fireEvent.click(await screen.findByRole("button", { name: "Expand child" }));
    await screen.findByText("depth");
    // The 8-field head read summarises the value; the expand itself loads one page.
    expect(objectFields.mock.calls.filter(([id, , limit]) => id === 2 && limit === 200)).toHaveLength(1);
  });

  it("an object that refers back to itself is not expanded again", async () => {
    show(3);
    expect(await screen.findByText("shown above")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Expand self" })).toBeNull();
  });

  it("a field's sensitive text stays hidden, whatever the object summary says", async () => {
    show(5);
    expect(await screen.findByText(/password · hidden/)).toBeTruthy();
    expect(screen.queryByText(/hunter2/)).toBeNull();
  });

  it("loading more fields asks only for the new page's summaries", async () => {
    show(6);
    await screen.findByText("r0");
    fireEvent.click(screen.getByRole("button", { name: "Load more fields" }));
    await screen.findByText("r399");
    await waitFor(() => expect(objectSummary.mock.calls.map(([ids]) => ids.length)).toEqual([200, 200]));
  });

  it("pages a large object 200 fields at a time", async () => {
    show(4);
    await screen.findByText("f0");
    expect(screen.getAllByRole("row")).toHaveLength(200);
    fireEvent.click(screen.getByRole("button", { name: "Load more fields" }));
    await waitFor(() => expect(screen.getAllByRole("row")).toHaveLength(400));
  });

  it("nested rows show their own size and what they keep alive", async () => {
    show(1);
    const row = (await screen.findByText("child")).closest("[role=row]")!;
    await waitFor(() => expect(row.textContent).toContain("2.0 KB"));
    expect(row.querySelector(".vt-own")!.textContent).toBe("16 B");
  });

  it("sizes show a dash until retention is built", async () => {
    retainedReady = false;
    show(1);
    const row = (await screen.findByText("child")).closest("[role=row]")!;
    await waitFor(() => expect(row.querySelector(".vt-kept")!.textContent).toBe("—"));
  });

  it("a map opens as its entries, with a switch to the raw fields", async () => {
    show(7);
    expect(await screen.findByText('"k1"')).toBeTruthy();
    expect(screen.queryByText("size")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show raw fields" }));
    expect(await screen.findByText("size")).toBeTruthy();
  });

  it("a hostile map key stays text", async () => {
    show(8);
    expect(await screen.findByText('"<b>x</b>"')).toBeTruthy();
    expect(document.querySelector(".vt b")).toBeNull();
  });
});
