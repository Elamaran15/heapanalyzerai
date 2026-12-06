import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { LocalRef } from "../../ipc/types";

vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: {
    objectFields: vi.fn(async (id: number) =>
      id === 0xa060
        ? { fields: [{ name: "value", type: "long", value: { kind: "primitive", display: "4242", ref: null, masked: false, reasons: [], preview: null } }], total: 1 }
        : id === 0xa020
          ? { fields: [{ name: "size", type: "int", value: { kind: "primitive", display: "5", ref: null, masked: false, reasons: [], preview: null } }], total: 1 }
          : { fields: [{ name: "sourceQueue", type: "java.lang.String", value: { kind: "null", display: "null", ref: null, masked: false, reasons: [], preview: null } }], total: 1 },
    ),
    objectSummary: vi.fn(async (ids: number[]) =>
      ids.map((id) => ({ id, class_name: id === 0xa060 ? "java.lang.Long" : id === 0xa020 ? "java.util.ArrayList" : "com.example.app.Order", kind: "instance", shallow_bytes: 24, length: null, preview: null, first_bytes_hex: null })),
    ),
    revealValue: vi.fn(),
  },
}));
const { LocalsTable } = await import("./LocalsTable");

const text = (t: string, masked = false) => ({ text: t, truncated: false, masked, reasons: masked ? (["password"] as const).slice() : [], untrusted: true as const });
const local = (object_id: number, class_name: string, preview: LocalRef["preview"] = null): LocalRef => ({ object_id, class_name, shallow_bytes: 24, retained_bytes: null, largest_reachable: null, preview });
const locals = [
  { ...local(0xa010, "com.example.app.Order"), retained_bytes: 4096, largest_reachable: { via_field: "items", class_name: "java.lang.Object[]", bytes: 2048, length: 3 } },
  local(0xa101, "java.lang.String", text("batch-0000-1111")),
  local(0xa103, "java.lang.String", text("hunter2", true)),
  local(0xa060, "java.lang.Long"),
  local(0xa020, "java.util.ArrayList"),
];
const show = (mode: "plain" | "expert" = "expert") =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocalsTable locals={locals} mode={mode} dump="d" />
    </QueryClientProvider>,
  );
afterEach(cleanup);

describe("LocalsTable", () => {
  it("leads with each local's value, then its type", () => {
    show();
    expect(screen.getAllByRole("columnheader").map((h) => h.textContent)).toEqual(["Expand", "Value", "Type", "Size", "Kept alive", "Actions"]);
    expect(screen.getByText('"batch-0000-1111"')).toBeTruthy();
  });

  it("shows a boxed number's value and a collection's size", async () => {
    show();
    expect(await screen.findByText("4242")).toBeTruthy();
    expect(await screen.findByText("ArrayList[5]")).toBeTruthy();
  });

  it("names a plain object's type once, not in both the value and type columns", () => {
    show();
    const row = screen.getByRole("button", { name: "Expand Order" }).closest("tr")!;
    expect(row.textContent!.match(/Order/g)).toHaveLength(1);
    expect(row.textContent).toContain("{…}");
  });

  it("keeps a sensitive value hidden", () => {
    show();
    expect(screen.queryByText(/hunter2/)).toBeNull();
    expect(screen.getByText(/password · hidden/)).toBeTruthy();
  });

  it("expands a local to show its fields", async () => {
    show();
    fireEvent.click(screen.getByRole("button", { name: "Expand Order" }));
    expect(await screen.findByText("sourceQueue")).toBeTruthy();
  });

  it("keeps the inspect action named by object id", () => {
    show();
    expect(screen.getByRole("button", { name: "Inspect 0xa010" })).toBeTruthy();
  });

  it("plain mode lists up to three values", () => {
    show("plain");
    expect(screen.getByText(/Order/)).toBeTruthy();
    expect(screen.getByText(/"batch-0000-1111"/)).toBeTruthy();
  });
  it("shows what each local keeps alive, and the biggest thing under it", () => {
    show();
    const row = screen.getByRole("button", { name: "Expand Order" }).closest("tr")!;
    expect(row.querySelector(".th-kept")!.textContent).toBe("4.0 KB2.0 KB in items (Object[])");
    const other = screen.getByRole("button", { name: "Expand Long" }).closest("tr")!;
    expect(other.querySelector(".th-kept")!.textContent).toBe("—");
  });
});
