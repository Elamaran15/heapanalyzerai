// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { OfflineBadge } from "./OfflineBadge";

vi.mock("../ipc/api", () => ({
  api: { privacyStatus: async () => ({ offline: true, purge_days: 30, mask_all: false }), setOffline: () => Promise.reject("audit log is locked") },
}));
afterEach(cleanup);

test("a failed setOffline shows its error and does not claim success", async () => {
  // jsdom has no <dialog> modal support
  HTMLDialogElement.prototype.showModal ||= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ||= function (this: HTMLDialogElement) { this.open = false; };
  render(<QueryClientProvider client={new QueryClient()}><OfflineBadge /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Offline: offline mode is on. Change" }));
  fireEvent.click(screen.getByRole("button", { name: "Allow network" }));
  expect((await screen.findByRole("alert")).textContent).toContain("audit log is locked");
});
