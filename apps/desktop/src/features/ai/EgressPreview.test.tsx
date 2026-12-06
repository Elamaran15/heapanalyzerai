// @vitest-environment jsdom
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { AiPreview } from "../../ipc/types";
import { EgressPreview } from "./EgressPreview";

beforeAll(() => {
  // jsdom has no <dialog> modal support
  HTMLDialogElement.prototype.showModal ||= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ||= function (this: HTMLDialogElement) { this.open = false; };
});
afterEach(cleanup);

const preview = (over: Partial<AiPreview> = {}): AiPreview => ({
  id: "p1",
  kind: "anthropic",
  destination: "api.anthropic.com",
  confirm_name: "api.anthropic.com",
  local: false,
  connection: "Anthropic API",
  model: "claude-opus-5-5",
  level: "redacted",
  findings: 2,
  snippets: 1,
  snippet_lines: 17,
  values_shown: 3,
  masked: 4,
  masked_by_reason: { password: 3, token: 1 },
  instruction_like: 1,
  tokens_in: 1200,
  tokens_out: 4096,
  cost_usd: 0.0867,
  quota_note: null,
  budget_usd: 2,
  spent_usd: 0.12,
  needs_consent: true,
  payload: "{\"findings\":[\"<img src=x onerror=alert(1)>\"]}",
  ...over,
});
const noop = () => {};
const props = { localId: null, onLevel: noop, onUseLocal: noop, onCancel: noop };

test("shows destination, model, counts, masked by reason, estimate and budget", () => {
  render(<EgressPreview preview={preview()} {...props} onSend={noop} />);
  expect(screen.getByRole("heading", { name: "Send data to api.anthropic.com?" })).toBeTruthy();
  const d = screen.getByRole("dialog");
  for (const t of ["Anthropic API", "claude-opus-5-5", "2 findings", "1 code snippet (17 lines)", "3 values shown", "4 masked", "password 3", "token 1", "1 instruction-like", "~1,200 tokens in / ~4,096 out", "≈ $0.09", "$0.12 of $2.00"])
    expect(d.textContent).toContain(t);
});

test("quota note replaces the price when there is no cost", () => {
  render(<EgressPreview preview={preview({ cost_usd: null, quota_note: "Uses your Claude Code plan quota" })} {...props} onSend={noop} />);
  expect(screen.getByRole("dialog").textContent).toContain("Uses your Claude Code plan quota");
});

test("Full values to a remote destination needs the typed name before Send", () => {
  const send = vi.fn();
  render(<EgressPreview preview={preview({ level: "full" })} {...props} onSend={send} />);
  const btn = screen.getByRole("button", { name: "Send" }) as HTMLButtonElement;
  expect(btn.disabled).toBe(true);
  const box = screen.getByLabelText("Type api.anthropic.com to confirm");
  fireEvent.change(box, { target: { value: "Anthropic API" } });
  expect(btn.disabled).toBe(true);
  fireEvent.change(box, { target: { value: " api.anthropic.com " } });
  expect(btn.disabled).toBe(false);
  fireEvent.click(btn);
  expect(send).toHaveBeenCalledWith(false, "api.anthropic.com");
});

test("View evidence sent shows it as text in a <pre>, labelled as the evidence part", () => {
  const { container } = render(<EgressPreview preview={preview()} {...props} onSend={noop} />);
  expect(container.querySelector("pre")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "View evidence sent" }));
  const pre = screen.getByLabelText("Evidence sent (the system prompt and answer schema are fixed and added to it)");
  expect(pre.tagName).toBe("PRE");
  expect(pre.textContent).toBe(preview().payload);
  expect(container.querySelector("img")).toBeNull();
});

test("level change re-previews; remember is passed to Send", () => {
  const level = vi.fn();
  const send = vi.fn();
  render(<EgressPreview preview={preview()} {...props} onLevel={level} onSend={send} />);
  fireEvent.change(screen.getByLabelText("What to send"), { target: { value: "summaries" } });
  expect(level).toHaveBeenCalledWith("summaries");
  fireEvent.click(screen.getByLabelText("Don't ask again for this dump at this level"));
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(send).toHaveBeenCalledWith(true, undefined);
  expect(screen.queryByRole("button", { name: "Use local model instead" })).toBeNull();
});

test("while a new preview is on its way nothing can be sent or changed", () => {
  render(<EgressPreview preview={preview()} {...props} localId="local-1" updating onSend={noop} />);
  expect((screen.getByRole("button", { name: "Send" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("button", { name: "Use local model instead" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByLabelText("What to send") as HTMLSelectElement).disabled).toBe(true);
  expect(screen.getByText("Updating…")).toBeTruthy();
  expect(screen.getByText("This becomes your active connection.")).toBeTruthy();
});

test("a local connection without a price runs on this computer, a remote one has unknown cost", () => {
  render(<EgressPreview preview={preview({ cost_usd: null, local: true })} {...props} onSend={noop} />);
  expect(screen.getByText(/Runs on this computer/)).toBeTruthy();
  cleanup();
  render(<EgressPreview preview={preview({ cost_usd: null })} {...props} onSend={noop} />);
  expect(screen.getByText(/cost unknown/)).toBeTruthy();
});
