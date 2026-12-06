import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import { isUnavailable } from "../../ipc/queries";
import type { AiKind, AiLevel, AiPreview, AiRunResult } from "../../ipc/types";
import { isLocalConn, useAiConfig } from "./AiConnections";
import { EgressPreview } from "./EgressPreview";

// A missing ai_status command means no AI yet, the same as no connection.
const status = () => api.aiStatus().catch((e) => (isUnavailable(e) ? null : Promise.reject(e)));
export const useAiStatus = () => useQuery({ queryKey: ["ai-status"], queryFn: status, retry: false, staleTime: Infinity });

export type Phase =
  | { s: "idle" }
  | { s: "busy"; what: string }
  | { s: "preview"; pv: AiPreview; error?: string; updating?: boolean }
  | { s: "running"; kind: AiKind; chars: number }
  | { s: "done"; r: AiRunResult }
  | { s: "error"; msg: string };

export const isCli = (k: AiKind) => k === "claude_code" || k === "codex";

/**
 * Preview → egress dialog → run, shared by assess, chat and story.
 * `prepare` builds the preview for a level; `judge` turns a result into an error message, or null when it is a result.
 */
export function useAiFlow(prepare: (level: AiLevel) => Promise<AiPreview>, judge: (r: AiRunResult) => string | null) {
  const qc = useQueryClient();
  const cfg = useAiConfig().data;
  const [phase, setPhase] = useState<Phase>({ s: "idle" });
  const cancelled = useRef(false);
  const active = cfg?.connections.find((c) => c.id === cfg.active) ?? null;
  const local = cfg?.connections.find((c) => isLocalConn(c) && c.id !== cfg.active) ?? null;
  const fail = (e: unknown) => setPhase({ s: "error", msg: String(e) });

  // Only the latest preview request may set state, so a slow answer never replaces a newer one.
  const seq = useRef(0);
  // Re-preview inside the open dialog: Send stays off until the new preview lands; ignored once the dialog is gone.
  const repreview = async (level: AiLevel, before?: () => Promise<unknown>) => {
    const n = ++seq.current;
    setPhase((p) => (p.s === "preview" ? { ...p, updating: true, error: undefined } : p));
    try {
      await before?.();
      const pv = await prepare(level);
      if (n === seq.current) setPhase((p) => (p.s === "preview" ? { s: "preview", pv } : p));
    } catch (e) {
      if (n === seq.current) setPhase((p) => (p.s === "preview" ? { ...p, updating: false, error: String(e) } : p));
    }
  };
  // After a run refused for consent or an expired preview: open the dialog on a fresh preview.
  const reopen = async (level: AiLevel) => {
    const n = ++seq.current;
    try {
      const pv = await prepare(level);
      if (n === seq.current) setPhase({ s: "preview", pv });
    } catch (e) {
      if (n === seq.current) fail(e);
    }
  };
  const run = async (pv: AiPreview, remember: boolean, consent: boolean, confirm?: string) => {
    const n = ++seq.current;
    cancelled.current = false;
    setPhase({ s: "running", kind: pv.kind, chars: 0 });
    try {
      const r = await api.aiRun(pv.id, remember, consent, confirm, (chars) => {
        if (n === seq.current) setPhase((p) => (p.s === "running" ? { ...p, chars } : p));
      });
      const why = judge(r);
      setPhase(why != null ? { s: "error", msg: why } : { s: "done", r });
    } catch (e) {
      if (cancelled.current) setPhase({ s: "idle" });
      // The backend wants an explicit Send for this destination: show the dialog for a fresh preview.
      else if (/^Confirm sending to |^The preview expired/.test(String(e))) await reopen(pv.level);
      else fail(e);
    } finally {
      await Promise.all(["ai-state", "findings"].map((k) => qc.invalidateQueries({ queryKey: [k] })));
    }
  };
  const start = async () => {
    const n = ++seq.current;
    setPhase({ s: "busy", what: "Preparing what would be sent…" });
    try {
      const pv = await prepare(active && isLocalConn(active) ? "full" : "redacted");
      if (n !== seq.current) return;
      if (pv.needs_consent) setPhase({ s: "preview", pv });
      else await run(pv, false, false);
    } catch (e) {
      fail(e);
    }
  };
  const cancel = () => {
    cancelled.current = true;
    api.aiCancel().catch(() => {});
  };

  const dialog =
    phase.s === "preview" ? (
      <EgressPreview
        key={phase.pv.id}
        preview={phase.pv}
        localId={local?.id ?? null}
        error={phase.error}
        updating={!!phase.updating}
        onLevel={(l) => void repreview(l)}
        onUseLocal={(id) =>
          void repreview("full", () =>
            api.aiSetActive(id).then(() => Promise.all(["ai-connections", "ai-status"].map((k) => qc.invalidateQueries({ queryKey: [k] })))),
          )
        }
        onCancel={() => {
          seq.current++;
          setPhase({ s: "idle" });
        }}
        onSend={(remember, confirm) => void run(phase.pv, remember, true, confirm)}
      />
    ) : null;

  const busy = phase.s === "busy" || phase.s === "running" || phase.s === "preview";
  return { phase, start, cancel, dialog, busy };
}

/** Chat and story progress: characters streamed so far, or a CLI that reports none. */
export function RunProgress({ phase, onCancel }: { phase: Extract<Phase, { s: "running" }>; onCancel: () => void }) {
  return (
    <p role="status" className="flex gap-2 items-center">
      {isCli(phase.kind) ? "Running your CLI…" : `Receiving… ${phase.chars} characters`}{" "}
      <button className="btn" onClick={onCancel}>Cancel</button>
    </p>
  );
}
