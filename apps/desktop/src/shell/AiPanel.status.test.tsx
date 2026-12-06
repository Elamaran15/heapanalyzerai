// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AiDetected, Connection, FindingReport } from "../ipc/types";

const cli: Connection = { id: "cc", label: "Claude Code", kind: "claude_code", base_url: "", models: { assessment: "", chat: "", summary: "" }, price: null, tier: null, probe_note: "Offline mode is on — not checked." };
const key: Connection = { id: "k", label: "Anthropic API", kind: "anthropic", base_url: "https://api.anthropic.com", models: { assessment: "m", chat: "m", summary: "m" }, price: null, tier: null, probe_note: null };
const s = vi.hoisted(() => ({
  active: null as Connection | null,
  offline: false,
  detected: [] as AiDetected[],
  probe: null as Connection | null,
  saved: null as Connection | null,
}));
const api = vi.hoisted(() => ({
  setOffline: vi.fn(async (o: boolean) => {
    s.offline = o;
    return { offline: o, purge_days: 30, mask_all: false };
  }),
  aiProbe: vi.fn(async () => {
    if (s.probe) s.active = s.probe;
    return s.probe!;
  }),
  aiSaveConnection: vi.fn(async (c: Connection) => {
    s.active = { ...c, id: "cc", ...(s.saved ?? {}) };
    return s.active;
  }),
  aiSetActive: vi.fn(async () => {}),
}));
const findings = { findings: [{ id: "f1", detector: "suspect", severity: "critical", title_plain: "One thread keeps 1.2 GB alive", title_expert: "x", evidence: [], retained_bytes: 1, fix: { summary: "", steps: [], before: "", after: "" }, confidence: "low", confidence_why: "" }], runs: [] } as unknown as FindingReport;
vi.mock("../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../ipc/api")>()),
  api: {
    ...api,
    aiStatus: async () => s.active,
    aiConnections: async () => ({ active: s.active?.id ?? null, connections: s.active ? [s.active] : [] }),
    aiDetect: async () => s.detected,
    privacyStatus: async () => ({ offline: s.offline, purge_days: 30, mask_all: false }),
    aiState: async () => ({ spent_usd: 0, budget_usd: 2, consents: [], assessments: {}, overrides: {}, chat: [], story: null, suggestions: [], rejected: [], analysis: null }),
    findings: async () => findings,
  },
}));
const { AiPanel } = await import("./AiPanel");

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <AiPanel go={() => {}} dump="d.hprof" onOpenReport={() => {}} onOpenFindings={() => {}} />
    </QueryClientProvider>,
  );
beforeEach(() => {
  Object.assign(s, { active: null, offline: false, detected: [], probe: null, saved: null });
  vi.clearAllMocks();
});
afterEach(cleanup);

test("a Claude Code on this computer is offered, and nothing is sent until one click uses it", async () => {
  s.detected = [{ kind: "codex", path: "C:/bin/codex.exe" }, { kind: "claude_code", path: "C:/bin/claude.exe" }];
  s.saved = { ...cli, tier: "full", probe_note: null };
  show();
  expect(await screen.findByRole("heading", { name: "Claude Code is on this computer" })).toBeTruthy();
  expect(api.aiSaveConnection).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Use Claude Code" }));
  expect(await screen.findByRole("button", { name: "Run AI analysis on the heap dump" })).toBeTruthy();
  // Claude Code first, even when Codex is listed first.
  expect(api.aiSaveConnection).toHaveBeenCalledWith(expect.objectContaining({ kind: "claude_code" }));
  expect(screen.getByText(/Using your Claude Code sign-in, no keys needed/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Use Codex CLI instead" })).toBeTruthy();
  expect(screen.queryByRole("group", { name: "How do you want to connect?" })).toBeNull();
});

test("nothing installed says how to get a tool; other ways keep the three choices", async () => {
  show();
  expect(await screen.findByRole("heading", { name: "Install an AI tool" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Other ways to connect" }));
  const group = await screen.findByRole("group", { name: "How do you want to connect?" });
  expect([...group.querySelectorAll("strong")].map((e) => e.textContent)).toEqual([
    "Claude Code or Codex you already use",
    "An API key (Anthropic, OpenAI or compatible)",
    "A model on this computer (Ollama)",
  ]);
  fireEvent.click(screen.getByRole("radio", { name: /^An API key/ }));
  fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "gemini" } });
  fireEvent.click(screen.getByText("Advanced"));
  expect((screen.getByLabelText("Base URL") as HTMLInputElement).value).toBe("https://generativelanguage.googleapis.com/v1beta/openai");
  expect((screen.getByLabelText("Assessment model") as HTMLInputElement).value).toBe("gemini-2.5-pro");
  expect(screen.getByText(/Gemini CLI is not offered/).closest("details")!.querySelector("summary")!.textContent).toBe("Use your own AI agent (MCP)");
});

test("installed but not signed in: the command to run and Check again; the app never takes a login", async () => {
  s.active = { ...cli, probe_note: "Not logged in · Please run /login" };
  s.detected = [{ kind: "claude_code", path: "C:/bin/claude.exe" }];
  show();
  expect(await screen.findByRole("heading", { name: "Sign in to Claude Code" })).toBeTruthy();
  expect(screen.getByText("claude")).toBeTruthy();
  expect(screen.queryByLabelText(/key|password/i)).toBeNull();
  s.probe = { ...cli, tier: "full", probe_note: null };
  fireEvent.click(screen.getByRole("button", { name: "Check again" }));
  expect(await screen.findByRole("button", { name: "Run AI analysis on the heap dump" })).toBeTruthy();
});

test("another failure shows the tool's own reason, never an empty one", async () => {
  s.active = { ...cli, probe_note: "Claude Code stopped with exit code 1 and printed nothing." };
  s.detected = [{ kind: "claude_code", path: "C:/bin/claude.exe" }];
  show();
  expect(await screen.findByRole("heading", { name: "Claude Code couldn't answer" })).toBeTruthy();
  expect(screen.getByText("Claude Code stopped with exit code 1 and printed nothing.")).toBeTruthy();
});

test("offline mode: one button allows the network and checks the tool", async () => {
  s.active = cli;
  s.offline = true;
  s.detected = [{ kind: "claude_code", path: "C:/bin/claude.exe" }];
  s.probe = { ...cli, tier: "full", probe_note: null };
  show();
  expect(await screen.findByRole("heading", { name: "AI needs network access" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Allow network" }));
  await waitFor(() => expect(api.setOffline).toHaveBeenCalledWith(false));
  await waitFor(() => expect(api.aiProbe).toHaveBeenCalledWith("cc"));
});

test("an API key connection still shows its check in plain words", async () => {
  s.active = key;
  s.probe = { ...key, probe_note: "HTTP 401 Unauthorized: invalid x-api-key" };
  show();
  expect(await screen.findByText("Not checked yet.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Check connection" }));
  expect(await screen.findByText("Key rejected. Check it, or create a new one.")).toBeTruthy();
});

test("once working, the run card leads and questions follow", async () => {
  s.active = { ...key, tier: "full" };
  show();
  expect(await screen.findByRole("button", { name: "Run AI analysis on the heap dump" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Review findings with AI" })).toBeNull();
  const q = await screen.findByRole("button", { name: "Why: One thread keeps 1.2 GB alive?" });
  fireEvent.click(q);
  expect((screen.getByLabelText(/Your question/) as HTMLTextAreaElement).value).toBe("Why: One thread keeps 1.2 GB alive?");
});
