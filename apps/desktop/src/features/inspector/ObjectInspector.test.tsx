import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FieldView, ObjectSummary } from "../../ipc/types";
import { useSelection } from "../../state/selection";

const sum = (id: number, class_name: string): ObjectSummary => ({ id, class_name, kind: "instance", shallow_bytes: 24, length: null, preview: null, first_bytes_hex: null });
const SUMS: Record<number, ObjectSummary> = { 1: sum(1, "com.example.app.Order"), 2: sum(2, "java.lang.Long") };
const FIELDS: Record<number, FieldView[]> = {
  1: [{ name: "accountId", type: "java.lang.Long", value: { kind: "ref", display: "@0x2", ref: 2, masked: false, reasons: [], preview: null } }],
  2: [{ name: "value", type: "long", value: { kind: "primitive", display: "4242", ref: null, masked: false, reasons: [], preview: null } }],
};
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: {
    objectSummary: vi.fn(async (ids: number[]) => ids.map((id) => SUMS[id] ?? sum(id, "java.lang.Object"))),
    objectFields: vi.fn(async (id: number, offset: number, limit: number) => ({ fields: (FIELDS[id] ?? []).slice(offset, offset + limit), total: (FIELDS[id] ?? []).length })),
    revealValue: vi.fn(),
  },
}));
const { ObjectInspector, inspect } = await import("./ObjectInspector");

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ObjectInspector dump="d" />
    </QueryClientProvider>,
  );
beforeEach(() => useSelection.getState().reset());
afterEach(cleanup);

describe("ObjectInspector", () => {
  it("has Back and Forward, disabled with no history", async () => {
    act(() => useSelection.getState().select({ object: 1 }));
    useSelection.setState({ past: [], future: [] });
    show();
    expect((await screen.findByRole("button", { name: "Back" })).hasAttribute("disabled")).toBe(true);
    expect(screen.getByRole("button", { name: "Forward" }).hasAttribute("disabled")).toBe(true);
  });

  it("Back returns to the object you came from", async () => {
    act(() => inspect(1));
    show();
    act(() => inspect(2));
    fireEvent.click(await screen.findByRole("button", { name: "Back" }));
    expect(useSelection.getState().object).toBe(1);
  });

  it("names the class briefly, with the full name on hover", async () => {
    act(() => inspect(1));
    show();
    const title = await screen.findByText("Order");
    expect(title.getAttribute("title")).toBe("com.example.app.Order");
  });

  it("shows a boxed number's value, not its address", async () => {
    act(() => inspect(1));
    show();
    expect(await screen.findByText("4242")).toBeTruthy();
  });
});
