import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";

const save = vi.fn(async (c: unknown, _key?: string) => c);
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: { aiSaveConnection: (c: unknown, k?: string) => save(c, k), aiSetActive: async () => {} },
}));
const { AiSetup, ConnectionForm } = await import("./AiSetup");

afterEach(() => {
  cleanup();
  save.mockClear();
});
const wrap = (ui: React.ReactNode) => render(<QueryClientProvider client={new QueryClient()}>{ui}</QueryClientProvider>);

describe("ConnectionForm", () => {
  it("refuses to connect without an API key", () => {
    wrap(<ConnectionForm kind="anthropic" onSaved={async () => {}} />);
    fireEvent.click(screen.getByRole("button", { name: /^Connect/ }));
    expect(screen.getByRole("alert").textContent).toBe("Paste your API key.");
    expect(save).not.toHaveBeenCalled();
  });

  it("a model on this computer needs no key", async () => {
    wrap(<ConnectionForm kind="local" onSaved={async () => {}} />);
    fireEvent.click(screen.getByRole("button", { name: /^Connect/ }));
    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  });
});

describe("AiSetup", () => {
  it("says where to get Claude Code or Codex and what signing in means", () => {
    wrap(<AiSetup detected={[]} onDone={() => {}} />);
    fireEvent.click(screen.getByRole("radio", { name: /Claude Code or Codex/ }));
    const note = screen.getByText(/Neither Claude Code nor Codex/).textContent!;
    expect(note).toMatch(/claude\.com\/claude-code/);
    expect(note).toMatch(/log in/);
  });

  it("the agent command has a Copy button", () => {
    wrap(<AiSetup detected={[]} onDone={() => {}} />);
    expect(screen.getByText("Use your own AI agent (MCP)")).toBeTruthy();
    expect(screen.getByRole("button", { name: /^Copy: / })).toBeTruthy();
  });
});
