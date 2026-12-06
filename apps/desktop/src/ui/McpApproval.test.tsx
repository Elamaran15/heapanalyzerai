// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { McpApprovalRequest } from "../ipc/api";

const h = vi.hoisted(() => ({
  onRequest: null as null | ((r: McpApprovalRequest) => void),
  decide: vi.fn(async () => {}),
}));
vi.mock("../ipc/api", () => ({
  api: {
    onMcpApproval: async (cb: (r: McpApprovalRequest) => void) => {
      h.onRequest = cb;
      return () => {};
    },
    onMcpApprovalClosed: async () => () => {},
    mcpDecide: h.decide,
  },
}));
import { McpApproval } from "./McpApproval";

afterEach(cleanup);

test("an MCP session prompt focuses Deny, shows the hostile name as text, and sends the chosen scope", async () => {
  // jsdom has no <dialog> modal support
  HTMLDialogElement.prototype.showModal ||= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ||= function (this: HTMLDialogElement) { this.open = false; };
  render(<McpApproval />);
  await act(async () => {});
  act(() => h.onRequest!({ id: 7, client: "<img src=x>‮evil", client_version: "1.0", pid: 42 }));
  const deny = await screen.findByRole("button", { name: "Deny" });
  expect(document.activeElement).toBe(deny);
  expect(screen.getByText("<img src=x>\\u202Eevil")).toBeTruthy();
  expect(document.querySelector("img")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Allow summaries" }));
  expect(h.decide).toHaveBeenCalledWith(7, "summaries");
});
