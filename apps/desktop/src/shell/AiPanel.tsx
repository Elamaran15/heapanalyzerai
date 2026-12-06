import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../ipc/api";
import type { AiDetected } from "../ipc/types";
import type { NavTarget } from "../app/router";
import { useAiConfig, useAiDetect } from "../features/ai/AiConnections";
import { AiSetup, connectCli } from "../features/ai/AiSetup";
import { ConnectionCheck } from "../features/ai/ConnectionCheck";
import { checkText, isCli } from "../features/ai/aiStatus";
import { useAiStatus } from "../features/ai/useAiFlow";
import { DetectedCard, InstallCard, RateFindings, RunCard, SignInCard } from "../features/ai/AiHome";
import { Chat } from "../features/ai/Chat";
import "../features/ai/ai.css";

/**
 * Minimal setup for developers: Claude Code or Codex found on this computer is offered, and used with its own
 * sign-in after one click. The panel
 * then shows one of: ready (the run card), not ready (one thing to fix), or nothing installed. Other ways to connect
 * (API key, local model) stay one click away.
 */
export function AiPanel({ go, dump, onOpenReport, onOpenFindings }: { go: (t: NavTarget) => void; dump: string | null; onOpenReport(): void; onOpenFindings(): void }) {
  const qc = useQueryClient();
  const conn = useAiStatus();
  const cfg = useAiConfig();
  const detected = useAiDetect();
  const privacy = useQuery({ queryKey: ["privacy"], queryFn: api.privacyStatus, staleTime: Infinity });
  const [other, setOther] = useState(false);
  const active = conn.data ?? null;
  const ready = !conn.isPending && !cfg.isPending && !detected.isPending;
  const found = (detected.data ?? []).find((d) => d.kind === active?.kind) ?? null;
  const offline = privacy.data?.offline ?? false;
  const switchTo = (d: AiDetected) =>
    connectCli(d.kind)
      .then((c) => api.aiSetActive(c.id))
      .then(() => Promise.all(["ai-connections", "ai-status"].map((k) => qc.invalidateQueries({ queryKey: [k] }))));

  const body = () => {
    if (!ready) return <p className="ai-center muted" role="status">Looking for Claude Code or Codex on this computer…</p>;
    if (other) return <AiSetup detected={detected.data ?? []} onDone={() => setOther(false)} onCancel={() => setOther(false)} />;
    if (!active) return detected.data?.length ? <DetectedCard detected={detected.data} onOther={() => setOther(true)} /> : <InstallCard onOther={() => setOther(true)} />;
    if (!checkText(active, offline, found != null).ok)
      return isCli(active) ? (
        <SignInCard c={active} offline={offline} found={found != null} onOther={() => setOther(true)} />
      ) : (
        <ConnectionCheck c={active} offline={offline} cliPath={found?.path ?? null} onChange={() => setOther(true)} />
      );
    if (!dump) return <p className="ai-center muted">Open a heap dump to analyse it with AI.</p>;
    const alt = (detected.data ?? []).find((d) => d.kind !== active.kind && isCli({ ...active, kind: d.kind })) ?? null;
    return (
      <>
        <RunCard dump={dump} conn={active} other={alt} onSwitch={switchTo} onOther={() => setOther(true)} onOpenReport={onOpenReport} />
        <RateFindings dump={dump} onOpenFindings={onOpenFindings} />
        <div className="ai-ask">
          <Chat key={dump} dump={dump} go={go} />
        </div>
      </>
    );
  };
  return (
    <section aria-labelledby="ai-title" className="ai-panel">
      <h2 id="ai-title" className="sr-only">AI assistant</h2>
      {body()}
    </section>
  );
}
