// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const h = vi.hoisted(() => ({
  preview: vi.fn(async (format: string, preset: string) => ({ text: `<b>${format}/${preset}</b>`, masked_count: 2, reasons: ["field_name", "email"] })),
  save: vi.fn(async () => "heap-report.txt" as string | null),
}));
vi.mock("../../ipc/api", () => ({ api: { exportPreview: h.preview, exportSave: h.save } }));
import { ExportDialog } from "./ExportDialog";

afterEach(cleanup);

test("previews the chosen format and audience, then saves through the API", async () => {
  // jsdom has no <dialog> modal support
  HTMLDialogElement.prototype.showModal ||= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ||= function (this: HTMLDialogElement) { this.open = false; };
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={qc}><ExportDialog dump="d" open onClose={() => {}} /></QueryClientProvider>);

  expect((await screen.findByTitle("Report preview")).getAttribute("sandbox")).toBe("");
  expect(screen.getByText("2 values masked (sensitive field, email).")).toBeTruthy();

  fireEvent.click(screen.getByLabelText("Jira"));
  fireEvent.click(screen.getByLabelText(/Customer-safe/));
  // Text formats show as text, never markup.
  expect((await screen.findByLabelText("Export preview")).textContent).toBe("<b>jira/customer_safe</b>");
  expect(h.preview).toHaveBeenLastCalledWith("jira", "customer_safe");

  fireEvent.click(screen.getByText("Save…"));
  await waitFor(() => expect(screen.getByText("Saved heap-report.txt")).toBeTruthy());
  expect(h.save).toHaveBeenCalledWith("jira", "customer_safe");

  h.save.mockRejectedValueOnce("The audit log could not be written, so nothing was saved: x");
  fireEvent.click(screen.getByText("Save…"));
  expect((await screen.findByRole("alert")).textContent).toContain("nothing was saved");
});
