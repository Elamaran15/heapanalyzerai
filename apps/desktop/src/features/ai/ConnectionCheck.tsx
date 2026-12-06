import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import type { Connection } from "../../ipc/types";
import { CLI_NAME, blockedByOffline, checkText, isCli, plainError, whereItGoes } from "./aiStatus";
import "./ai.css";

/**
 * A connection that is set up but not working yet: one line per thing to fix, each with its one action.
 * Every action ends in a visible result; nothing finishes silently.
 */
export function ConnectionCheck({ c, offline, cliPath, onChange }: { c: Connection; offline: boolean; cliPath: string | null; onChange(): void }) {
  const qc = useQueryClient();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const refresh = () => Promise.all(["ai-connections", "ai-status", "privacy", "ai-detect"].map((k) => qc.invalidateQueries({ queryKey: [k] })));
  const act = (what: string, f: () => Promise<unknown>) => {
    setBusy(what);
    setError(null);
    return f()
      .then(refresh, (e) => setError(plainError(String(e))))
      .finally(() => setBusy(null));
  };
  const state = checkText(c, offline, cliPath != null);
  const blocked = blockedByOffline(c, offline);
  return (
    <div className="ai-check">
      <h3 className="font-semibold">{c.label}</h3>
      <p className="muted text-sm">{whereItGoes(c)}</p>
      <ul className="ai-checklist" aria-label="Connection check">
        {isCli(c) && (
          <li data-ok={cliPath != null || undefined}>
            {cliPath != null ? <>✓ Installed <span className="mono muted text-sm">{cliPath}</span></> : <>✗ {CLI_NAME[c.kind]} is not installed on this computer. Install it and sign in.</>}
          </li>
        )}
        {blocked ? (
          <li>
            ✗ <span>{state.text}</span>{" "}
            <button className="btn btn-primary" disabled={!!busy} onClick={() => act("offline", () => api.setOffline(false))}>Turn off offline mode</button>
          </li>
        ) : (
          <li data-ok={state.ok || undefined} role="status">
            {state.ok ? "✓" : "•"} <span>{busy === "check" ? "Checking…" : state.text}</span>{" "}
            <button className="btn btn-primary" disabled={!!busy} onClick={() => act("check", () => api.aiProbe(c.id))}>Check connection</button>
          </li>
        )}
      </ul>
      {error && <p role="alert">{error}</p>}
      <div className="flex gap-2 mt-3">
        <button className="btn" disabled={!!busy} onClick={onChange}>Change</button>
        <button className="btn" disabled={!!busy} onClick={() => act("remove", () => api.aiRemoveConnection(c.id))}>Remove</button>
      </div>
    </div>
  );
}
