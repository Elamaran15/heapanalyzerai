// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Masked } from "./Masked";

// A plain function, not vi.fn: vitest 5 re-throws a rejection it tracks on a mock's result.
let impl: (id: number, field?: string) => Promise<string>;
const calls: unknown[][] = [];
vi.mock("../ipc/api", () => ({ api: { revealValue: (...a: unknown[]) => (calls.push(a), impl(...(a as [number, string?]))) } }));
beforeEach(() => (calls.length = 0));
afterEach(cleanup);

const masked = (text = "[redacted: sensitive field]") => (
  <Masked text={text} masked reasons={["field_name"]} target={{ id: 7, field: "password" }} name="password" />
);

test("unmasked text renders as is", () => {
  render(<Masked text="hello" masked={false} reasons={[]} target={{ id: 7 }} name="value" />);
  expect(screen.getByText("hello")).toBeTruthy();
  expect(screen.queryByRole("button")).toBeNull();
});

test("masked shows a chip and no plaintext", () => {
  render(masked());
  expect(screen.getByText("sensitive field · hidden")).toBeTruthy();
  expect(screen.queryByText(/redacted/)).toBeNull();
  expect(screen.getByRole("button", { name: "Reveal password (sensitive field). This is logged." })).toBeTruthy();
});

test("reveal shows the value, and remounting masks it again", async () => {
  impl = async () => "hunter2";
  const { unmount } = render(masked());
  fireEvent.click(screen.getByRole("button", { name: /Reveal password/ }));
  expect(await screen.findByText("hunter2")).toBeTruthy();
  expect(calls).toEqual([[7, "password"]]);
  unmount();
  render(masked());
  expect(screen.getByText("sensitive field · hidden")).toBeTruthy();
  expect(screen.queryByText("hunter2")).toBeNull();
});

test("a failed reveal shows the error, not the value", async () => {
  impl = () => Promise.reject("Nothing to reveal for 0x7");
  render(masked());
  fireEvent.click(screen.getByRole("button", { name: /Reveal password/ }));
  expect(await screen.findByText("Nothing to reveal for 0x7")).toBeTruthy();
  expect(screen.queryByText("hunter2")).toBeNull();
});

test("revealed markup renders literally", async () => {
  impl = async () => "<b>x</b>";
  const { container } = render(masked());
  fireEvent.click(screen.getByRole("button", { name: /Reveal password/ }));
  expect(await screen.findByText("<b>x</b>")).toBeTruthy();
  expect(container.querySelector("b")).toBeNull();
});
