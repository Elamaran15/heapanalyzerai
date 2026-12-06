import { visibleText } from "../../ipc/escape";
import type { AiTier, Connection } from "../../ipc/types";

/** Same rule as ai-core `Connection::is_local`: an HTTP API on a loopback host. */
export function isLocalConn(c: Connection): boolean {
  if (c.kind !== "anthropic" && c.kind !== "open_ai") return false;
  try {
    const h = new URL(c.base_url.trim()).hostname.replace(/^\[|\]$/g, "").toLowerCase();
    return h === "localhost" || h === "::1" || /^127(\.\d{1,3}){3}$/.test(h);
  } catch {
    return false;
  }
}

export const isCli = (c: Connection) => c.kind === "claude_code" || c.kind === "codex";
export const TIER: Record<AiTier, string> = { full: "Full agent", single_shot: "Single-shot", chat_only: "Chat only" };
export const tierOk = (t: AiTier | null) => t === "full" || t === "single_shot";
export const CLI_NAME: Partial<Record<Connection["kind"], string>> = { claude_code: "Claude Code", codex: "Codex CLI" };

/** Where this connection sends facts, in plain words. */
export function whereItGoes(c: Connection): string {
  if (isCli(c)) return `Data goes to ${c.kind === "codex" ? "OpenAI" : "Anthropic"} through ${CLI_NAME[c.kind]}`;
  if (isLocalConn(c)) return "Nothing leaves this computer";
  try {
    return `Data goes to ${new URL(c.base_url).host}`;
  } catch {
    return `Data goes to ${c.base_url}`;
  }
}

/** Offline mode blocks every connection except a model on this computer (backend `net_allowed`). */
export const blockedByOffline = (c: Connection, offline: boolean) => offline && (isCli(c) || !isLocalConn(c));

/** A provider or tool message in plain words; unknown text is shown escaped. */
export function plainError(msg: string): string {
  if (/\b401\b|unauthori[sz]ed|invalid.*key/i.test(msg)) return "Key rejected. Check it, or create a new one.";
  if (/\b403\b|forbidden|permission/i.test(msg)) return "Access denied. This key or account cannot use that model.";
  if (/\b429\b|rate.?limit|quota|usage limit/i.test(msg)) return "Usage limit reached. Try again later.";
  if (/not found on PATH|not found|ENOENT/i.test(msg)) return "Not found on this computer. Install it and sign in, then check again.";
  return visibleText(msg).text;
}

/**
 * The connection's state as one plain line. `ok` only once it has been checked and can run reviews.
 * Order matters: offline mode first (nothing else can be checked), then a missing tool, then the last check.
 */
export function checkText(c: Connection, offline: boolean, cliFound: boolean): { ok: boolean; text: string } {
  if (blockedByOffline(c, offline)) return { ok: false, text: "Offline mode is on, so AI cannot send anything." };
  if (isCli(c) && !cliFound) return { ok: false, text: `${CLI_NAME[c.kind]} was not found on this computer. Install it and sign in, then check again.` };
  if (c.tier == null) {
    const note = c.probe_note && !/offline mode/i.test(c.probe_note) ? plainError(c.probe_note) : null;
    return { ok: false, text: note ?? "Not checked yet." };
  }
  if (!tierOk(c.tier)) return { ok: false, text: `It answered, but can only chat (${TIER[c.tier]}), so it cannot review findings.` };
  return { ok: true, text: "Working" };
}
