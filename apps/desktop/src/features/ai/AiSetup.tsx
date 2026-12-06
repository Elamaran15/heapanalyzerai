import { useState, type ChangeEvent, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import type { AiDetected, AiKind, Connection } from "../../ipc/types";
import { CLI_NAME, isLocalConn } from "./aiStatus";
import { CopyLine } from "../../shell/Welcome";
import "./ai.css";

type Way = "cli" | "key" | "local";
const empty = { assessment: "", chat: "", summary: "" };
const blank = (label: string, kind: AiKind, base_url: string): Connection => ({ id: "", label, kind, base_url, models: { ...empty }, price: null, tier: null, probe_note: null });
const PRESETS = {
  anthropic: { ...blank("Anthropic API", "anthropic", "https://api.anthropic.com"), models: { assessment: "claude-opus-5-5", chat: "claude-opus-5-5", summary: "claude-haiku-5-5" }, price: { input: 4, output: 20 } },
  openai: blank("OpenAI-compatible", "open_ai", "https://api.openai.com/v1"),
  // Gemini's OpenAI-compatible endpoint. The Gemini CLI is not offered: it cannot run without tools.
  gemini: { ...blank("Google Gemini", "open_ai", "https://generativelanguage.googleapis.com/v1beta/openai"), models: { assessment: "gemini-2.5-pro", chat: "gemini-2.5-pro", summary: "gemini-2.5-flash" } },
  local: blank("Local model", "open_ai", "http://localhost:11434/v1"),
};
type FormKind = keyof typeof PRESETS;

/** Saves a Claude Code or Codex connection; saving also checks it (sign-in, offline mode). */
export const connectCli = (kind: AiKind) => api.aiSaveConnection(blank(CLI_NAME[kind] ?? kind, kind, ""));

const WAYS: [Way, string, string][] = [
  ["cli", "Claude Code or Codex you already use", "Uses the tool you are signed in to. Data goes to its provider."],
  ["key", "An API key (Anthropic, OpenAI or compatible)", "Data goes to the provider you choose. You see what is sent before it goes."],
  ["local", "A model on this computer (Ollama)", "Nothing leaves this computer."],
];

/** First-time setup: one choice, one connect step. The check happens on the next screen. */
export function AiSetup({ detected, onDone, onCancel }: { detected: AiDetected[]; onDone(): void; onCancel?: () => void }) {
  const qc = useQueryClient();
  const [way, setWay] = useState<Way | null>(null);
  const [cli, setCli] = useState<AiKind | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const saved = async (c: Connection) => {
    await api.aiSetActive(c.id);
    await Promise.all(["ai-connections", "ai-status"].map((k) => qc.invalidateQueries({ queryKey: [k] })));
    onDone();
  };
  const useCli = (kind: AiKind) => {
    setBusy(true);
    setError(null);
    connectCli(kind).then(saved, (e) => setError(String(e))).finally(() => setBusy(false));
  };
  const chosen = cli ?? detected[0]?.kind ?? null;
  return (
    <div className="ai-setup">
      <p>AI can explain the findings and answer questions about this dump. Everything works without it.</p>
      <fieldset className="ai-ways">
        <legend className="font-semibold">How do you want to connect?</legend>
        {WAYS.map(([id, title, note]) => (
          <label key={id} className="ai-way" data-checked={way === id || undefined}>
            <input type="radio" name="ai-way" checked={way === id} onChange={() => setWay(id)} />
            <span>
              <strong>{title}</strong>
              {id === "cli" && detected.length > 0 && <span className="tag ai-found">Found on this computer</span>}
              <span className="muted block text-sm">{note}</span>
            </span>
          </label>
        ))}
      </fieldset>
      {way === "cli" &&
        (detected.length === 0 ? (
          <p className="ai-note">
            Neither Claude Code nor Codex was found on this computer. Install one (Claude Code from claude.com/claude-code, Codex CLI
            from github.com/openai/codex), run it once in a terminal and log in to your account there, then{" "}
            <button className="btn" onClick={() => qc.invalidateQueries({ queryKey: ["ai-detect"] })}>Look again</button>
          </p>
        ) : (
          <div className="flex gap-2 items-center mt-2">
            {detected.length > 1 && (
              <select aria-label="Which tool" value={chosen ?? ""} onChange={(e) => setCli(e.target.value as AiKind)}>
                {detected.map((d) => <option key={d.kind} value={d.kind}>{CLI_NAME[d.kind]}</option>)}
              </select>
            )}
            <button className="btn btn-primary" disabled={busy || !chosen} onClick={() => chosen && useCli(chosen)}>
              {busy ? "Connecting…" : `Use ${CLI_NAME[chosen!] ?? "it"}`}
            </button>
          </div>
        ))}
      {way === "key" && <KeyForm onSaved={saved} />}
      {way === "local" && <ConnectionForm kind="local" onSaved={saved} />}
      {error && <p role="alert">{error}</p>}
      {onCancel && <button className="btn mt-3" onClick={onCancel}>Cancel</button>}
      <details className="ai-dev mt-4">
        <summary>Use your own AI agent (MCP)</summary>
        <p className="mt-2">
          Lets an agent you already use (for example Claude Code) ask this app read-only questions about your dumps. Add this command to the
          agent's MCP server settings, with the folder that holds your dumps in place of <code className="mono">&lt;folder&gt;</code>:
        </p>
        <CopyLine label="Command" text="heapai mcp --allow-dir <folder>" />
        <p className="mt-2 text-sm muted">
          It opens no network port and asks you here before an agent session can read anything. In the agent, start with the{" "}
          <code className="mono">analyze_oom</code> prompt. Where the agent sends the answers depends on that agent.
        </p>
        {/* Its tools can only be narrowed by an allow-list, never switched off, so it could read files here. */}
        <p className="ai-note">Gemini CLI is not offered: it has no way to run without tools, so it could read files on this computer. Use a Google Gemini API key instead (An API key, then Google Gemini).</p>
      </details>
    </div>
  );
}

function KeyForm({ onSaved }: { onSaved(c: Connection): Promise<void> }) {
  const [kind, setKind] = useState<FormKind>("anthropic");
  return (
    <div className="mt-2">
      <label className="flex gap-2 items-center">
        Provider
        <select aria-label="Provider" value={kind} onChange={(e) => setKind(e.target.value as FormKind)}>
          <option value="anthropic">Anthropic</option>
          <option value="openai">OpenAI or compatible</option>
          <option value="gemini">Google Gemini</option>
        </select>
      </label>
      <ConnectionForm key={kind} kind={kind} onSaved={onSaved} />
    </div>
  );
}

/** `edit`: an existing connection, prefilled and saved under its id; an empty key keeps the stored one. */
export function ConnectionForm({ kind, edit, onSaved }: { kind: FormKind; edit?: Connection; onSaved(c: Connection): Promise<unknown> }) {
  const [c, setC] = useState<Connection>(() => structuredClone(edit ?? PRESETS[kind]));
  const [key, setKey] = useState("");
  const [pin, setPin] = useState(c.price ? String(c.price.input) : "");
  const [pout, setPout] = useState(c.price ? String(c.price.output) : "");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const model = (m: keyof Connection["models"]) => ({ value: c.models[m], onChange: (e: ChangeEvent<HTMLInputElement>) => setC({ ...c, models: { ...c.models, [m]: e.target.value } }) });

  const save = (e: FormEvent) => {
    e.preventDefault();
    const [i, o] = [Number(pin), Number(pout)];
    // A provider needs a key; only a server on this computer (Ollama, a local proxy) may run without one.
    if (kind !== "local" && !edit && !key.trim() && !isLocalConn(c)) return setError("Paste your API key.");
    if ((pin || pout) && !(pin && pout && i >= 0 && o >= 0 && Number.isFinite(i) && Number.isFinite(o))) return setError("Give both prices as numbers of dollars per million tokens, or leave both empty.");
    setSaving(true);
    setError(null);
    api
      .aiSaveConnection({ ...c, price: pin ? { input: i, output: o } : null }, kind === "local" ? undefined : key)
      .then((saved) => {
        setKey("");
        return onSaved(saved);
      })
      .catch((err) => setError(String(err)))
      .finally(() => setSaving(false));
  };

  return (
    <form className="ai-form" onSubmit={save} aria-label={edit ? "Edit AI connection" : "New AI connection"} autoComplete="off">
      {kind !== "local" && (
        <>
          <label htmlFor="ai-key">API key</label>
          <input id="ai-key" type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} aria-describedby="ai-key-note" />
          <span />
          <span id="ai-key-note" className="text-sm muted">{edit ? "Leave empty to keep the stored key. " : ""}Stored in the system keychain, never shown again.</span>
        </>
      )}
      {kind === "local" && (
        <>
          <label htmlFor="ai-url">Address</label>
          <input id="ai-url" required value={c.base_url} onChange={(e) => setC({ ...c, base_url: e.target.value })} />
          <label htmlFor="ai-m-c">Model name</label>
          <input id="ai-m-c" value={c.models.chat} onChange={(e) => setC({ ...c, models: { assessment: e.target.value, chat: e.target.value, summary: e.target.value } })} placeholder="for example llama3.1" />
        </>
      )}
      <details className="ai-advanced">
        <summary>Advanced</summary>
        <div className="ai-form">
          <label htmlFor="ai-label">Label</label>
          <input id="ai-label" required value={c.label} onChange={(e) => setC({ ...c, label: e.target.value })} />
          {kind !== "local" && (
            <>
              <label htmlFor="ai-url">Base URL</label>
              <input id="ai-url" required value={c.base_url} onChange={(e) => setC({ ...c, base_url: e.target.value })} />
            </>
          )}
          <label htmlFor="ai-m-a">Assessment model</label>
          <input id="ai-m-a" {...model("assessment")} />
          <label htmlFor="ai-m-c2">Chat model</label>
          <input id="ai-m-c2" {...model("chat")} />
          <label htmlFor="ai-m-s">Summary model</label>
          <input id="ai-m-s" {...model("summary")} />
          <label htmlFor="ai-p-in">Price in, $ per Mtok (optional)</label>
          <input id="ai-p-in" inputMode="decimal" value={pin} onChange={(e) => setPin(e.target.value)} />
          <label htmlFor="ai-p-out">Price out, $ per Mtok (optional)</label>
          <input id="ai-p-out" inputMode="decimal" value={pout} onChange={(e) => setPout(e.target.value)} />
        </div>
      </details>
      <span />
      <div>
        <button className="btn btn-primary" type="submit" disabled={saving}>{saving ? "Connecting and checking…" : "Connect"}</button>
        {error && <p role="alert">{error}</p>}
      </div>
    </form>
  );
}
