import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { NavTarget } from "../../app/router";
import { api } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useFindings } from "../../ipc/queries";
import type { AiRunResult } from "../../ipc/types";
import { ConfirmDialog } from "../../ui/ConfirmDialog";
import { AiClaims, useAiState } from "./AssessmentBadge";
import { useAiConfig } from "./AiConnections";
import { RunProgress, useAiFlow, useAiStatus, type Phase } from "./useAiFlow";
import "./ai.css";

export const MAX_QUESTION = 2000;
const v = (s: string, max?: number) => visibleText(s, max).text;
const prov = (t: { connection: string; model: string }) => `AI-generated · ${v(t.connection)} · ${v(t.model)}`;
// The backend sets failed_reason when it got no valid answer; a missing turn without one is still a failure.
const judge = (what: "chat" | "story") => (r: AiRunResult) => (r[what] ? null : v(r.failed_reason ?? "The AI gave no usable answer."));

function Failure({ phase, retry, disabled }: { phase: Phase; retry: () => void; disabled?: boolean }) {
  if (phase.s !== "error") return null;
  return (
    <div role="alert">
      <p className="text-sm">{v(phase.msg)}</p>
      <button className="btn" disabled={disabled} onClick={retry}>Retry</button>
    </div>
  );
}

/** Starting points built from this dump's findings (titles only; escaped), plus one general question. */
export function suggestedQuestions(findings: { title_plain: string }[]): string[] {
  return [...findings.slice(0, 3).map((f) => `Why: ${v(f.title_plain)}?`), "What should I fix first?"];
}

/** Questions about this dump. Chips narrow what is sent to the chosen findings; none means all of them. */
export function Chat({ dump, go }: { dump: string; go: (t: NavTarget) => void }) {
  const qc = useQueryClient();
  const findings = useFindings(dump).data?.findings ?? [];
  const history = useAiState(dump).data?.chat ?? [];
  const [chips, setChips] = useState<string[]>([]);
  const [adding, setAdding] = useState(false);
  const [q, setQ] = useState("");
  const [confirmClear, setConfirmClear] = useState(false);
  const [clearError, setClearError] = useState<string | null>(null);
  const { phase, start, cancel, dialog, busy } = useAiFlow((level) => api.aiPreview(level, "chat", q, chips), judge("chat"));
  const sent = useRef("");
  const ask = () => {
    sent.current = q;
    start();
  };
  // An answered question is in the history; clear the box unless the user already typed a new one.
  useEffect(() => {
    if (phase.s === "done") setQ((cur) => (cur === sent.current ? "" : cur));
  }, [phase.s]);
  const title = (id: string) => v(findings.find((f) => f.id === id)?.title_plain ?? id);
  const len = [...q].length;
  const cantAsk = busy || !q.trim() || len > MAX_QUESTION;
  const clear = () =>
    api.aiChatClear().then(
      (s) => {
        qc.setQueryData(["ai-state", dump], s);
        setConfirmClear(false);
        setClearError(null);
      },
      (e) => setClearError(String(e)),
    );

  return (
    <section aria-labelledby="ai-chat-title" className="mt-6">
      <h3 id="ai-chat-title" className="font-semibold">Ask about this dump</h3>
      <ul aria-label="Findings in the question" className="flex flex-wrap gap-2 mt-2">
        {chips.map((id) => (
          <li key={id} className="cite ai-chip">
            {title(id)}{" "}
            <button aria-label={`Remove ${title(id)}`} onClick={() => setChips((c) => c.filter((x) => x !== id))}>×</button>
          </li>
        ))}
      </ul>
      {adding ? (
        <select
          aria-label="Add finding"
          className="mt-2"
          autoFocus
          value=""
          onBlur={() => setAdding(false)}
          onKeyDown={(e) => e.key === "Escape" && setAdding(false)}
          onChange={(e) => {
            if (e.target.value) setChips((c) => [...c, e.target.value]);
            setAdding(false);
          }}
        >
          <option value="">Choose a finding…</option>
          {findings.filter((f) => !chips.includes(f.id)).map((f) => (
            <option key={f.id} value={f.id}>{v(f.title_plain)}</option>
          ))}
        </select>
      ) : (
        <button className="btn mt-2" disabled={findings.length === chips.length} onClick={() => setAdding(true)}>+ Add finding</button>
      )}
      {history.length === 0 && (
        <ul aria-label="Suggested questions" className="flex flex-wrap gap-2 mt-2">
          {suggestedQuestions(findings).map((s) => (
            <li key={s}>
              <button className="btn ai-suggest" onClick={() => setQ(s)}>{s}</button>
            </li>
          ))}
        </ul>
      )}
      <label className="block mt-2">
        Your question
        <textarea className="ai-question" rows={3} value={q} onChange={(e) => setQ(e.target.value)} />
      </label>
      <div className="flex gap-2 items-center">
        <span className={len > MAX_QUESTION ? "text-sm" : "text-sm muted"}>{len} / {MAX_QUESTION}</span>
        <span className="sr-only" aria-live="polite">{len > MAX_QUESTION ? `Over ${MAX_QUESTION} characters` : ""}</span>
        <button className="btn btn-primary" disabled={cantAsk} onClick={ask}>Ask</button>
      </div>
      {phase.s === "busy" && <p role="status">{phase.what}</p>}
      {phase.s === "running" && <RunProgress phase={phase} onCancel={cancel} />}
      <Failure phase={phase} retry={ask} disabled={cantAsk} />
      {dialog}
      {history.length > 0 && (
        <>
          <ol aria-label="Chat history" className="mt-4">
            {history.map((t, i) => (
              <li key={`${t.at}-${i}`} className="ai-turn">
                <p className="ai-q">{v(t.question, MAX_QUESTION)}</p>
                <AiClaims claims={t.claims} go={go} />
                <span className="ai-prov">{prov(t)}</span>
              </li>
            ))}
          </ol>
          <button className="btn" onClick={() => setConfirmClear(true)}>Delete chat history</button>
        </>
      )}
      <ConfirmDialog
        open={confirmClear}
        title="Delete chat history?"
        body="Every question and answer for this analysis is removed. This cannot be undone."
        confirm="Delete"
        cancel="Keep"
        error={clearError}
        onConfirm={() => void clear()}
        onCancel={() => {
          setConfirmClear(false);
          setClearError(null);
        }}
      />
    </section>
  );
}

/** The AI's version of the incident story, under the deterministic one. Hidden while no AI connection is on. */
export function AiSummary({ dump, go }: { dump: string; go: (t: NavTarget) => void }) {
  const conn = useAiStatus();
  const cfg = useAiConfig();
  const story = useAiState(dump).data?.story ?? null;
  const { phase, start, cancel, dialog, busy } = useAiFlow((level) => api.aiPreview(level, "story"), judge("story"));
  if (!conn.data || !cfg.data) return null;
  return (
    <section aria-labelledby="ai-summary-title" className="mt-6">
      <h2 id="ai-summary-title" className="font-semibold">AI summary</h2>
      {story && (
        <>
          <AiClaims claims={story.claims} go={go} />
          <span className="ai-prov">{prov(story)}</span>
        </>
      )}
      <div>
        <button className="btn mt-2" disabled={busy} onClick={start}>{story ? "Rewrite" : "Write an AI summary"}</button>
      </div>
      {phase.s === "busy" && <p role="status">{phase.what}</p>}
      {phase.s === "running" && <RunProgress phase={phase} onCancel={cancel} />}
      <Failure phase={phase} retry={start} />
      {dialog}
    </section>
  );
}
