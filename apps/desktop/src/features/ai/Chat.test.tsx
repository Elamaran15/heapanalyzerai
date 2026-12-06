// @vitest-environment jsdom
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AiChatTurn, AiPreview, AiState, Connection } from "../../ipc/types";

const conn: Connection = { id: "c1", label: "Anthropic API", kind: "anthropic", base_url: "https://api.anthropic.com", models: { assessment: "m", chat: "m", summary: "m" }, price: null, tier: "full", probe_note: null };
const pv: AiPreview = {
  id: "p1", kind: "anthropic", destination: "api.anthropic.com", confirm_name: "api.anthropic.com", local: false, connection: "Anthropic API", model: "m", level: "redacted",
  findings: 1, snippets: 0, snippet_lines: 0, values_shown: 0, masked: 0, masked_by_reason: {}, instruction_like: 0,
  tokens_in: 1, tokens_out: 1, cost_usd: null, quota_note: null, budget_usd: 2, spent_usd: 0, needs_consent: false, payload: "{}",
};
const turn: AiChatTurn = {
  question: "Why <b>did</b> it crash?",
  claims: [{ text: "See [the guide](https://evil.example) ![x](https://evil.example/x.png) **now**.", kind: "observed", citations: [{ kind: "object", id: 0x7f01b8 }, { kind: "finding", id: "f1" }] }],
  connection: "Anthropic API",
  model: "m",
  at: "t",
};
const h = vi.hoisted(() => ({ state: null as unknown, progress: null as null | ((n: number) => void), finish: null as null | ((r: unknown) => void) }));
vi.mock("../../ipc/api", () => ({
  api: {
    aiStatus: async () => conn,
    aiConnections: async () => ({ active: "c1", connections: [conn] }),
    aiState: async () => h.state,
    findings: async () => ({ findings: [{ id: "f1", title_plain: "Big buffer" }, { id: "f2", title_plain: "Static list" }], runs: [] }),
    aiPreview: vi.fn(async () => pv),
    aiRun: vi.fn((_id: string, _r: boolean, _c: boolean, _x: string | undefined, onProgress: (n: number) => void) => {
      h.progress = onProgress;
      return new Promise((r) => (h.finish = r));
    }),
    aiCancel: async () => {},
    aiChatClear: vi.fn(async () => ({ ...(h.state as AiState), chat: [] })),
  },
}));
import { Chat } from "./Chat";
import { api } from "../../ipc/api";

const state = (chat: AiChatTurn[]): AiState => ({ spent_usd: 0, budget_usd: 2, consents: [], assessments: {}, overrides: {}, chat, story: null });
const show = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Chat dump="d.hprof" go={() => {}} />
    </QueryClientProvider>,
  );

beforeAll(() => {
  HTMLDialogElement.prototype.showModal ||= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ||= function (this: HTMLDialogElement) { this.open = false; };
});
afterEach(cleanup);

test("chips are added from the findings and removable; they go to the preview", async () => {
  h.state = state([]);
  show();
  const add = (await screen.findByRole("button", { name: "+ Add finding" })) as HTMLButtonElement;
  await waitFor(() => expect(add.disabled).toBe(false));
  fireEvent.click(add);
  fireEvent.change(screen.getByLabelText("Add finding"), { target: { value: "f2" } });
  const chips = screen.getByRole("list", { name: "Findings in the question" });
  expect(chips.textContent).toContain("Static list");
  fireEvent.click(screen.getByRole("button", { name: "+ Add finding" }));
  fireEvent.change(screen.getByLabelText("Add finding"), { target: { value: "f1" } });
  fireEvent.click(screen.getByRole("button", { name: "Remove Static list" }));
  expect(chips.textContent).not.toContain("Static list");
  expect(chips.textContent).toContain("Big buffer");
  fireEvent.change(screen.getByLabelText("Your question"), { target: { value: "why?" } });
  fireEvent.click(screen.getByRole("button", { name: "Ask" }));
  await waitFor(() => expect(api.aiPreview).toHaveBeenCalledWith("redacted", "chat", "why?", ["f1"]));
  await act(async () => h.finish!({ chat: turn, story: null, failed_reason: null, assessments: [], failed: [], spent_usd: 0, budget_usd: 2, warning: null }));
});

test("Ask is off for an empty question or one over 2000 characters", async () => {
  h.state = state([]);
  show();
  const ask = (await screen.findByRole("button", { name: "Ask" })) as HTMLButtonElement;
  expect(ask.disabled).toBe(true);
  fireEvent.change(screen.getByLabelText("Your question"), { target: { value: "   " } });
  expect(ask.disabled).toBe(true);
  fireEvent.change(screen.getByLabelText("Your question"), { target: { value: "x".repeat(2000) } });
  expect(ask.disabled).toBe(false);
  expect(screen.getByText("2000 / 2000")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Your question"), { target: { value: "x".repeat(2001) } });
  expect(ask.disabled).toBe(true);
  expect(screen.getByText("2001 / 2000")).toBeTruthy();
});

test("progress shows characters received; a failure shows the reason with Retry", async () => {
  h.state = state([]);
  show();
  fireEvent.change(await screen.findByLabelText("Your question"), { target: { value: "why?" } });
  fireEvent.click(screen.getByRole("button", { name: "Ask" }));
  await screen.findByText(/Receiving… 0 characters/);
  await act(async () => h.progress!(480));
  expect(screen.getByText(/Receiving… 480 characters/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
  await act(async () => h.finish!({ chat: null, story: null, failed_reason: "The answer was cut off.", assessments: [], failed: [], spent_usd: 0, budget_usd: 2, warning: null }));
  expect((await screen.findByRole("alert")).textContent).toContain("The answer was cut off.");
  expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
});

test("history renders through Claim: plain question, no links or images, citation chips and provenance", async () => {
  h.state = state([turn]);
  const { container } = show();
  const list = await screen.findByRole("list", { name: "Chat history" });
  expect(list.textContent).toContain("Why <b>did</b> it crash?");
  expect(list.querySelector("b")).toBeNull();
  expect(list.querySelector("a")).toBeNull();
  expect(list.querySelector("img")).toBeNull();
  expect(list.querySelector("strong")?.textContent).toBe("now");
  expect(list.textContent).toContain("the guide");
  expect(screen.getByRole("button", { name: "0x7f01b8" })).toBeTruthy();
  expect(list.textContent).toContain("finding f1");
  expect(list.textContent).toContain("AI-generated · Anthropic API · m");
  expect(container.querySelector("a")).toBeNull();
});

test("Delete chat history asks first and clears on confirm", async () => {
  h.state = state([turn]);
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Delete chat history" }));
  expect(api.aiChatClear).not.toHaveBeenCalled();
  const dlg = screen.getByRole("dialog", { name: "Delete chat history?" });
  fireEvent.click(within(dlg).getByRole("button", { name: "Delete" }));
  await waitFor(() => expect(api.aiChatClear).toHaveBeenCalledTimes(1));
  await waitFor(() => expect(screen.queryByRole("list", { name: "Chat history" })).toBeNull());
});
