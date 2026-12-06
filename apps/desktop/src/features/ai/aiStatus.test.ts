import { describe, expect, it } from "vitest";
import type { Connection } from "../../ipc/types";
import { checkText, plainError, whereItGoes } from "./aiStatus";

const conn = (over: Partial<Connection> = {}): Connection => ({ id: "c", label: "Anthropic API", kind: "anthropic", base_url: "https://api.anthropic.com", models: { assessment: "", chat: "", summary: "" }, price: null, tier: "full", probe_note: null, ...over });
const cli = (over: Partial<Connection> = {}) => conn({ label: "Claude Code", kind: "claude_code", base_url: "", ...over });

describe("checkText", () => {
  it("says offline mode blocks a cloud or command-line connection, first", () => {
    expect(checkText(conn(), true, true)).toEqual({ ok: false, text: "Offline mode is on, so AI cannot send anything." });
    expect(checkText(cli({ tier: null }), true, false).text).toBe("Offline mode is on, so AI cannot send anything.");
  });
  it("lets a model on this computer work while offline", () => {
    expect(checkText(conn({ label: "Local model", kind: "open_ai", base_url: "http://localhost:11434/v1" }), true, false)).toEqual({ ok: true, text: "Working" });
  });
  it("says a command-line tool is missing", () => {
    expect(checkText(cli(), false, false).text).toBe("Claude Code was not found on this computer. Install it and sign in, then check again.");
  });
  it("is honest about a connection never checked, and ignores a stale offline note", () => {
    expect(checkText(conn({ tier: null }), false, true)).toEqual({ ok: false, text: "Not checked yet." });
    expect(checkText(cli({ tier: null, probe_note: "Offline mode is on — not checked." }), false, true).text).toBe("Not checked yet.");
  });
  it("cannot review with a chat-only connection", () => {
    expect(checkText(conn({ tier: "chat_only" }), false, true).ok).toBe(false);
  });
});

describe("plainError", () => {
  it("turns provider errors into plain words", () => {
    expect(plainError("HTTP 401 Unauthorized")).toBe("Key rejected. Check it, or create a new one.");
    expect(plainError("429 Too Many Requests")).toBe("Usage limit reached. Try again later.");
    expect(plainError("Claude Code was not found on PATH.")).toBe("Not found on this computer. Install it and sign in, then check again.");
  });
  it("escapes anything else", () => {
    const rlo = String.fromCharCode(0x202e);
    expect(plainError(`odd${rlo}text`)).toBe(`odd${String.fromCharCode(92)}u202Etext`);
  });
});

it("says where data goes in plain words", () => {
  expect(whereItGoes(cli())).toBe("Data goes to Anthropic through Claude Code");
  expect(whereItGoes(conn({ base_url: "http://localhost:11434/v1", kind: "open_ai" }))).toBe("Nothing leaves this computer");
});
