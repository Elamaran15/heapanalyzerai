// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AiPreview, AiRunResult, Connection } from "../ipc/types";

const conn: Connection = { id: "c1", label: "Anthropic API", kind: "anthropic", base_url: "https://api.anthropic.com", models: { assessment: "m", chat: "m", summary: "m" }, price: null, tier: "full", probe_note: null };
const pv = (id: string, level: AiPreview["level"]): AiPreview => ({
  id, kind: "anthropic", destination: "api.anthropic.com", confirm_name: "api.anthropic.com", local: false, connection: "Anthropic API", model: "m", level,
  findings: 1, snippets: 0, snippet_lines: 0, values_shown: 0, masked: 0, masked_by_reason: {}, instruction_like: 0,
  tokens_in: 1, tokens_out: 1, cost_usd: null, quota_note: null, budget_usd: 2, spent_usd: 0, needs_consent: true, payload: "{}",
});
const h = vi.hoisted(() => ({ resolve: null as null | ((p: unknown) => void), calls: 0, analysis: null as unknown }));
vi.mock("../ipc/api", () => ({
  api: {
    aiStatus: async () => conn,
    aiConnections: async () => ({ active: "c1", connections: [conn] }),
    aiDetect: async () => [],
    privacyStatus: async () => ({ offline: false, purge_days: 30, mask_all: false }),
    aiState: async () => ({ spent_usd: 0, budget_usd: 2, consents: [], assessments: {}, overrides: {}, chat: [], story: null, suggestions: [], rejected: [], analysis: h.analysis }),
    findings: async () => ({ findings: [], runs: [] }),
    aiPreview: (level: AiPreview["level"]) => {
      h.calls++;
      if (h.calls === 1) return Promise.resolve(pv("p1", level));
      return new Promise((r) => (h.resolve = r));
    },
    aiRun: vi.fn(),
    aiCancel: vi.fn(async () => {}),
  },
}));
import { AiPanel } from "./AiPanel";
import { api } from "../ipc/api";

beforeAll(() => {
  HTMLDialogElement.prototype.showModal ||= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ||= function (this: HTMLDialogElement) { this.open = false; };
});
beforeEach(() => {
  h.calls = 0;
  h.analysis = null;
});
afterEach(cleanup);

const RUN = "Run AI analysis on the heap dump";
const show = (onOpenReport = vi.fn()) => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AiPanel go={() => {}} dump="d.hprof" onOpenReport={onOpenReport} onOpenFindings={() => {}} />
    </QueryClientProvider>,
  );
  return onOpenReport;
};
const result = (extra: Partial<AiRunResult>): AiRunResult => ({ assessments: [], failed: [], spent_usd: 0, budget_usd: 2, warning: null, chat: null, story: null, failed_reason: null, suggestions: [], rejected: [], ...extra });

test("after a level change Send stays disabled until the new preview arrives", async () => {
  show();
  fireEvent.click(await screen.findByRole("button", { name: RUN }));
  const send = (await screen.findByRole("button", { name: "Send" })) as HTMLButtonElement;
  expect(send.disabled).toBe(false);
  fireEvent.change(screen.getByLabelText("What to send"), { target: { value: "summaries" } });
  expect(((await screen.findByRole("button", { name: "Send" })) as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByText("Updating…")).toBeTruthy();
  await act(async () => h.resolve!(pv("p2", "summaries")));
  const fresh = (await screen.findByRole("button", { name: "Send" })) as HTMLButtonElement;
  expect(fresh.disabled).toBe(false);
  expect((screen.getByLabelText("What to send") as HTMLSelectElement).value).toBe("summaries");
});

test("while it runs, the card shows which step it is on, the time so far, and Cancel", async () => {
  vi.mocked(api.aiRun).mockReturnValueOnce(new Promise(() => {}));
  show();
  fireEvent.click(await screen.findByRole("button", { name: RUN }));
  fireEvent.click(await screen.findByRole("button", { name: "Send" }));
  const card = (await screen.findByText("AI analysis in progress")).closest("[role=status]")!;
  const steps = [...card.querySelectorAll("li")].map((li) => li.getAttribute("data-state"));
  expect(steps).toEqual(["done", "done", "now"]);
  expect(card.textContent).toMatch(/\d+ s so far/);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(api.aiCancel).toHaveBeenCalled();
});

test("a failed analysis says why in the card and offers Try again", async () => {
  vi.mocked(api.aiRun).mockResolvedValueOnce(result({ failed_reason: "The answer was cut off (max tokens)." }));
  show();
  fireEvent.click(await screen.findByRole("button", { name: RUN }));
  fireEvent.click(await screen.findByRole("button", { name: "Send" }));
  expect((await screen.findByRole("alert")).textContent).toBe("The AI analysis couldn't complete: The answer was cut off (max tokens). The engine's findings are unaffected.");
  expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy();
});

test("a finished analysis opens its report tab, and the card offers it again", async () => {
  const analysis = { summary: [], issues: [{ title: "t", finding_id: null, severity: "high", where: [], why: [], flow: [], fix: [] }], connection: "c", model: "m", at: "t", playbook: "oom-3", tokens_in: 48210, tokens_out: 6904 };
  vi.mocked(api.aiRun).mockImplementationOnce(async () => {
    h.analysis = analysis;
    return result({ analysis } as Partial<AiRunResult>);
  });
  const open = show();
  fireEvent.click(await screen.findByRole("button", { name: RUN }));
  fireEvent.click(await screen.findByRole("button", { name: "Send" }));
  await waitFor(() => expect(open).toHaveBeenCalledTimes(1));
  expect(await screen.findByRole("heading", { name: "AI report ready" })).toBeTruthy();
  expect(screen.getByText("Tokens used: 48,210 sent, 6,904 received.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Open AI report" }));
  expect(open).toHaveBeenCalledTimes(2);
});

const rate = async (r: AiRunResult) => {
  vi.mocked(api.aiRun).mockResolvedValueOnce(r);
  const findings = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AiPanel go={() => {}} dump="d.hprof" onOpenReport={() => {}} onOpenFindings={findings} />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Rate each finding with AI" }));
  fireEvent.click(await screen.findByRole("button", { name: "Send" }));
  return findings;
};
const rated = { finding_id: "x", label: "likely-real", why: [], would_change: [], connection: "c", model: "m", at: "t" } as const;

test("rating each finding is the quieter second action; when done it opens the Findings screen with the counts", async () => {
  const s = { kind: "suspect_object", object_id: 1 } as const;
  const confirmed = { suggestion: s, class_name: "com.a.Cache", retained_bytes: 1, instances: null, elements: null };
  const open = await rate(result({
    assessments: [rated] as unknown as AiRunResult["assessments"],
    failed: [["a", "R1"], ["b", "R1"], ["c", "R2"]],
    suggestions: [{ confirmed, why: [], connection: "c", model: "m", playbook: "oom-3", at: "t" }],
    rejected: [{ suggestion: s, reason: "keeps only 2.0 MB alive" }],
  } as Partial<AiRunResult>));
  await waitFor(() => expect(open).toHaveBeenCalledTimes(1));
  expect(screen.getByText(/1 finding rated, 3 could not complete/)).toBeTruthy();
  expect(screen.getByText(/1 AI suggestion confirmed by the engine, 1 rejected/)).toBeTruthy();
  // Each distinct reason once.
  expect(screen.getAllByText("R1")).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "Open findings" }));
  expect(open).toHaveBeenCalledTimes(2);
});

test("nothing rated is an error with the reason, and the engine's findings stand", async () => {
  await rate(result({ failed: [["a", "The answer was cut off (max tokens)."], ["b", "The answer was cut off (max tokens)."]] }));
  expect((await screen.findByRole("alert")).textContent).toBe("The AI answer was rejected: The answer was cut off (max tokens). The engine's findings are unaffected.");
  expect(screen.getByRole("button", { name: "Rate each finding with AI" })).toBeTruthy();
});
