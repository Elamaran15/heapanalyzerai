import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Loader2, Check as Done, Circle, Sparkles } from "lucide-react";
import { api } from "../../ipc/api";
import type { AiDetected, AiRunResult, Connection } from "../../ipc/types";
import { visibleText } from "../../ipc/escape";
import { CopyLine } from "../../shell/Welcome";
import { connectCli } from "./AiSetup";
import { useAiState } from "./AssessmentBadge";
import { CLI_NAME, plainError } from "./aiStatus";
import { usd } from "./EgressPreview";
import { useAiFlow, type Phase } from "./useAiFlow";
import "./ai.css";

const refresh = (qc: ReturnType<typeof useQueryClient>) => Promise.all(["ai-connections", "ai-status", "ai-detect", "privacy"].map((k) => qc.invalidateQueries({ queryKey: [k] })));

/**
 * Claude Code or Codex found on this computer, not used yet: one click connects it. Nothing is sent before that
 * click, not even the sign-in check (a tiny request through the tool).
 */
export function DetectedCard({ detected, onOther }: { detected: AiDetected[]; onOther(): void }) {
  const qc = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const first = detected.find((d) => d.kind === "claude_code") ?? detected[0];
  const other = detected.find((d) => d.kind !== first.kind) ?? null;
  const use = (d: AiDetected) => {
    setBusy(true);
    setError(null);
    connectCli(d.kind)
      .then((c) => api.aiSetActive(c.id))
      .then(() => refresh(qc), (e) => setError(plainError(String(e))))
      .finally(() => setBusy(false));
  };
  const name = CLI_NAME[first.kind] ?? first.kind;
  return (
    <div className="ai-card ai-hero">
      <Sparkles size={22} aria-hidden="true" className="ai-hero-mark" />
      <h3>{name} is on this computer</h3>
      <p className="muted">Uses your own {name} sign-in, no keys needed. Nothing is sent until you choose to.</p>
      <button className="btn btn-primary ai-run" disabled={busy} onClick={() => use(first)}>{busy ? "Checking your sign-in…" : `Use ${name}`}</button>
      {error && <p role="alert">{error}</p>}
      <p className="ai-meta text-sm">
        {other && (
          <>
            <button className="btn-link" disabled={busy} onClick={() => use(other)}>Use {CLI_NAME[other.kind]} instead</button>
            {" · "}
          </>
        )}
        <button className="btn-link" onClick={onOther}>Other ways to connect</button>
      </p>
    </div>
  );
}

/** Screen C: no Claude Code or Codex on this computer. */
export function InstallCard({ onOther }: { onOther(): void }) {
  const qc = useQueryClient();
  return (
    <div className="ai-card">
      <h3>Install an AI tool</h3>
      <p className="muted">
        AI analysis uses Claude Code or Codex on this computer, with your own sign-in. Install one, sign in once in a terminal, then
        look again.
      </p>
      <p className="text-sm">Claude Code: claude.com/claude-code · Codex: github.com/openai/codex</p>
      <div className="ai-card-actions">
        <button className="btn btn-primary" onClick={() => qc.invalidateQueries({ queryKey: ["ai-detect"] })}>Look again</button>
        <button className="btn btn-ghost" onClick={onOther}>Other ways to connect</button>
      </div>
      <p className="muted text-sm">An API key, or a model on this computer (Ollama).</p>
    </div>
  );
}

/** Screen B: the tool is there but cannot answer yet: offline mode, not signed in, or another reason in its words. */
export function SignInCard({ c, offline, found, onOther }: { c: Connection; offline: boolean; found: boolean; onOther(): void }) {
  const qc = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const name = CLI_NAME[c.kind] ?? c.label;
  const act = (f: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    f()
      .then(() => refresh(qc), (e) => setError(plainError(String(e))))
      .finally(() => setBusy(false));
  };
  const check = () => act(() => api.aiProbe(c.id));
  const note = c.probe_note ? plainError(c.probe_note) : null;
  const signIn = !!note && /log ?in|sign ?in|auth|credential/i.test(note);
  let body;
  if (offline)
    body = (
      <>
        <h3>AI needs network access</h3>
        <p className="muted">Offline mode is on, so nothing can be sent to {name}. Allowing the network lets {name} reach its provider.</p>
        <div className="ai-card-actions">
          <button className="btn btn-primary" disabled={busy} onClick={() => act(() => api.setOffline(false).then(() => api.aiProbe(c.id)))}>Allow network</button>
        </div>
      </>
    );
  else if (!found)
    body = (
      <>
        <h3>{name} isn't on this computer</h3>
        <p className="muted">Install it and sign in once in a terminal, then look again.</p>
        <div className="ai-card-actions">
          <button className="btn btn-primary" disabled={busy} onClick={() => act(() => refresh(qc).then(() => api.aiProbe(c.id)))}>Look again</button>
        </div>
      </>
    );
  else
    body = (
      <>
        <h3>{signIn || !note ? `Sign in to ${name}` : `${name} couldn't answer`}</h3>
        {note && <p className="muted">{note}</p>}
        <p>Open a terminal, run this and sign in there. This app never sees your login.</p>
        <CopyLine label="Command" text={c.kind === "codex" ? "codex login" : "claude"} />
        <div className="ai-card-actions">
          <button className="btn btn-primary" disabled={busy} onClick={check}>{busy ? "Checking…" : "Check again"}</button>
        </div>
      </>
    );
  return (
    <div className="ai-card">
      {body}
      {error && <p role="alert">{error}</p>}
      <button className="btn btn-ghost ai-card-foot" onClick={onOther}>Other ways to connect</button>
    </div>
  );
}

/** Tokens a run used, as the provider reported them; nothing when it reported none. */
export const tokensText = (i?: number, o?: number, cost?: number | null) =>
  i || o ? `Tokens used: ${(i ?? 0).toLocaleString("en-US")} sent, ${(o ?? 0).toLocaleString("en-US")} received${cost != null ? `, ${usd(cost)}` : ""}.` : null;

const STEPS = ["Prepare the evidence", "Approve what's sent", "Claude analyses the dump and your code; the engine checks every statement"];
const stepOf = (p: Phase) => (p.s === "busy" ? 0 : p.s === "preview" ? 1 : p.s === "running" ? 2 : -1);

function Elapsed() {
  const [s, setS] = useState(0);
  useEffect(() => {
    const t = setInterval(() => setS((x) => x + 1), 1000);
    return () => clearInterval(t);
  }, []);
  return <>{s >= 60 ? `${Math.floor(s / 60)} min ${s % 60} s` : `${s} s`}</>;
}

/** The analysis in progress: which step it is on, how long so far, and a way out. */
export function Progress({ phase, onCancel, title = "AI analysis in progress" }: { phase: Phase; onCancel(): void; title?: string }) {
  const at = stepOf(phase);
  return (
    <div className="ai-card" role="status" aria-live="polite">
      <h3>{title}</h3>
      <ol className="ai-steps">
        {STEPS.map((t, i) => (
          <li key={t} data-state={i < at ? "done" : i === at ? "now" : "next"}>
            {i < at ? <Done size={16} aria-hidden="true" /> : i === at ? <Loader2 size={16} className="ai-spin" aria-hidden="true" /> : <Circle size={16} aria-hidden="true" />}
            <span>{t}</span>
            <span className="sr-only">{i < at ? " (done)" : i === at ? " (in progress)" : ""}</span>
          </li>
        ))}
      </ol>
      <div className="ai-bar" aria-hidden="true"><span /></div>
      <p className="muted text-sm">
        <Elapsed /> so far · usually 1 to 4 minutes
        {phase.s === "running" && phase.chars > 0 ? ` · ${phase.chars.toLocaleString("en-US")} characters received` : ""}
      </p>
      {phase.s === "running" && <button className="btn" onClick={onCancel}>Cancel</button>}
    </div>
  );
}

function Budget({ dump }: { dump: string }) {
  const qc = useQueryClient();
  const st = useAiState(dump);
  const [edit, setEdit] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (!st.data) return null;
  const set = (val: string) => {
    const n = Number(val);
    setEdit(false);
    if (!(n > 0)) return;
    api.aiSetBudget(n).then((s) => {
      setError(null);
      qc.setQueryData(["ai-state", dump], s);
    }, (e) => setError(String(e)));
  };
  return (
    <>
      {edit ? (
        <label className="inline-flex gap-1 items-center">
          Budget, $
          <input autoFocus type="number" min="0.01" max="1000" step="0.5" defaultValue={st.data.budget_usd} onBlur={(e) => set(e.target.value)} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} className="w-20" />
        </label>
      ) : (
        <button className="btn-link" onClick={() => setEdit(true)}>
          up to {usd(st.data.budget_usd)}
          <span className="sr-only"> per dump, change budget</span>
        </button>
      )}
      {error && <span role="alert">{error}</span>}
    </>
  );
}

/**
 * Screen A: one centred action. While it runs the card shows the steps; once a report exists it offers to open it
 * in its own tab, download it, or run again.
 */
export function RunCard({ dump, conn, other, onSwitch, onOther, onOpenReport }: {
  dump: string;
  conn: Connection;
  /** Another CLI found on this computer, offered as a switch. */
  other: AiDetected | null;
  onSwitch(d: AiDetected): void;
  onOther(): void;
  onOpenReport(): void;
}) {
  const st = useAiState(dump);
  const [saved, setSaved] = useState<{ ok: boolean; text: string } | null>(null);
  const opened = useRef(false);
  const { phase, start, cancel, dialog } = useAiFlow(
    (level) => api.aiPreview(level, "analysis"),
    (r) => (r.analysis ? null : `The AI analysis couldn't complete: ${visibleText(r.failed_reason ?? "no answer came back").text.replace(/\.$/, "")}. The engine's findings are unaffected.`),
  );
  // A finished run opens its report once.
  useEffect(() => {
    if (phase.s === "done" && !opened.current) {
      opened.current = true;
      onOpenReport();
    }
    if (phase.s !== "done") opened.current = false;
  }, [phase.s, onOpenReport]);
  const a = st.data?.analysis ?? null;
  const name = CLI_NAME[conn.kind] ?? conn.label;
  const download = async () => {
    setSaved(null);
    try {
      const f = await api.aiAnalysisSave();
      if (f) setSaved({ ok: true, text: `Saved ${visibleText(f).text}` });
    } catch (e) {
      setSaved({ ok: false, text: visibleText(String(e)).text });
    }
  };
  if (phase.s === "busy" || phase.s === "preview" || phase.s === "running")
    return (
      <>
        <Progress phase={phase} onCancel={cancel} />
        {dialog}
      </>
    );
  return (
    <div className="ai-card ai-hero">
      <Sparkles size={22} aria-hidden="true" className="ai-hero-mark" />
      <h3>{a ? "AI report ready" : "Analyse this heap dump with AI"}</h3>
      <p className="muted">
        {a
          ? `${a.issues.length} issue${a.issues.length === 1 ? "" : "s"}, each with where it occurs, why, the code flow and how to fix it.`
          : "Finds each issue, where it happens in your code, why, and how to fix it. Every statement is checked against the dump."}
      </p>
      {phase.s === "error" && <p role="alert">{phase.msg}</p>}
      {a && tokensText(a.tokens_in, a.tokens_out, phase.s === "done" ? phase.r.cost_usd : null) && (
        <p className="ai-meta text-sm">{tokensText(a.tokens_in, a.tokens_out, phase.s === "done" ? phase.r.cost_usd : null)}</p>
      )}
      {a ? (
        <div className="ai-card-actions">
          <button className="btn btn-primary" onClick={onOpenReport}>Open AI report</button>
          <button className="btn" onClick={download}>Download .md</button>
          <button className="btn btn-ghost" onClick={start}>Run again</button>
        </div>
      ) : (
        <button className="btn btn-primary ai-run" onClick={start}>
          {phase.s === "error" ? "Try again" : "Run AI analysis on the heap dump"}
        </button>
      )}
      {saved && <p role={saved.ok ? "status" : "alert"}>{saved.text}</p>}
      <p className="ai-meta text-sm">
        Using your {name} sign-in, no keys needed · <Budget dump={dump} /> · you see what's sent first
      </p>
      <p className="ai-meta text-sm">
        {other && (
          <>
            <button className="btn-link" onClick={() => onSwitch(other)}>Use {CLI_NAME[other.kind]} instead</button>
            {" · "}
          </>
        )}
        <button className="btn-link" onClick={onOther}>Other ways to connect</button>
      </p>
      {dialog}
    </div>
  );
}

/** Distinct failure reasons, printable (they can echo provider or AI text). */
const reasons = (r: AiRunResult) => [...new Set(r.failed.map(([, why]) => visibleText(why).text))];

/**
 * The quieter second action: the AI rates each engine finding (likely real or by design). The ratings show on the
 * Findings screen, which opens when the run is done.
 */
export function RateFindings({ dump, onOpenFindings }: { dump: string; onOpenFindings(): void }) {
  const qc = useQueryClient();
  const opened = useRef(false);
  const { phase, start, cancel, dialog } = useAiFlow(
    (level) => api.aiPreview(level),
    (r) => {
      qc.setQueryData(["ai-failed", dump], Object.fromEntries(r.failed));
      const why = reasons(r);
      // Nothing rated: that is an error, not a result; the engine's findings still stand.
      return r.assessments.length === 0 && why.length > 0 ? `The AI answer was rejected: ${why[0].replace(/\.$/, "")}. The engine's findings are unaffected.` : null;
    },
  );
  useEffect(() => {
    if (phase.s === "done" && !opened.current) {
      opened.current = true;
      onOpenFindings();
    }
    if (phase.s !== "done") opened.current = false;
  }, [phase.s, onOpenFindings]);
  if (phase.s === "busy" || phase.s === "preview" || phase.s === "running")
    return (
      <div className="ai-rate">
        <Progress phase={phase} onCancel={cancel} title="Rating each finding" />
        {dialog}
      </div>
    );
  return (
    <div className="ai-rate ai-meta text-sm">
      {phase.s === "done" ? (
        <div role="status">
          <p>
            {phase.r.assessments.length} finding{phase.r.assessments.length === 1 ? "" : "s"} rated, {phase.r.failed.length} could not complete.{" "}
            {(phase.r.suggestions?.length ?? 0) + (phase.r.rejected?.length ?? 0) > 0 &&
              `${phase.r.suggestions.length} AI suggestion${phase.r.suggestions.length === 1 ? "" : "s"} confirmed by the engine, ${phase.r.rejected.length} rejected. `}
            <button className="btn-link" onClick={onOpenFindings}>Open findings</button>
          </p>
          {tokensText(phase.r.tokens_in, phase.r.tokens_out, phase.r.cost_usd) && <p>{tokensText(phase.r.tokens_in, phase.r.tokens_out, phase.r.cost_usd)}</p>}
          {reasons(phase.r).length > 0 && (
            <ul className="list-disc pl-6 text-left">
              {reasons(phase.r).map((w) => <li key={w}>{w}</li>)}
            </ul>
          )}
          {phase.r.warning && <p role="alert">{phase.r.warning}</p>}
        </div>
      ) : (
        <p>
          {phase.s === "error" && <><span role="alert">{phase.msg}</span>{" "}</>}
          Also: <button className="btn-link" onClick={start}>Rate each finding with AI</button> (likely real, or by design), shown on the Findings screen.
        </p>
      )}
      {dialog}
    </div>
  );
}
