import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import type { AiAnalysis, AiClaim, AiIssueSeverity } from "../../ipc/types";
import type { NavTarget } from "../../app/router";
import { visibleText } from "../../ipc/escape";
import { AiClaims, useAiState } from "./AssessmentBadge";
import { tokensText } from "./AiHome";
import "../findings/findings.css";
import "./ai.css";

const SEVERITY: Record<AiIssueSeverity, string> = { critical: "Critical", high: "High", medium: "Medium", low: "Low" };
const v = (s: string) => visibleText(s).text;

function Section({ title, claims, go, ordered = false }: { title: string; claims: AiClaim[]; go: (t: NavTarget) => void; ordered?: boolean }) {
  return (
    <section className="ai-report-sec">
      <h4>{title}</h4>
      {ordered ? (
        <ol className="ai-report-flow">{claims.map((c, i) => <li key={i}><AiClaims claims={[c]} go={go} /></li>)}</ol>
      ) : (
        <AiClaims claims={claims} go={go} />
      )}
    </section>
  );
}

/**
 * The AI analysis as its own page: the issues listed first, then per issue where / why / code flow / fix, each a
 * checked claim whose citations open the code, thread or object. The Markdown view is exactly what Download saves.
 */
export function AiReport({ analysis, go }: { analysis: AiAnalysis; go: (t: NavTarget) => void }) {
  const [view, setView] = useState<"report" | "md">("report");
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const md = useQuery({ queryKey: ["ai-analysis-md", analysis.at], queryFn: api.aiAnalysisMarkdown, enabled: view === "md" });
  const save = async () => {
    setSaving(true);
    setStatus(null);
    try {
      const name = await api.aiAnalysisSave();
      if (name) setStatus({ ok: true, text: `Saved ${v(name)}` });
    } catch (e) {
      setStatus({ ok: false, text: v(String(e)) });
    } finally {
      setSaving(false);
    }
  };
  const n = analysis.issues.length;
  return (
    <article className="ai-report-page" aria-labelledby="ai-report-title">
      <header className="ai-report-head">
        <div className="min-w-0">
          <h1 id="ai-report-title">AI report</h1>
          <p className="muted text-sm">
            {n} issue{n === 1 ? "" : "s"}, every statement checked against the dump.{" "}
            {[analysis.connection, analysis.model, analysis.playbook && `playbook ${analysis.playbook}`, analysis.at].filter(Boolean).map(v).join(", ")}.
          </p>
          {tokensText(analysis.tokens_in, analysis.tokens_out) && <p className="muted text-sm">{tokensText(analysis.tokens_in, analysis.tokens_out)}</p>}
        </div>
        <div className="flex gap-2 items-center shrink-0">
          <div role="group" aria-label="Report view" className="ai-seg">
            <button aria-pressed={view === "report"} onClick={() => setView("report")}>Report</button>
            <button aria-pressed={view === "md"} onClick={() => setView("md")}>Markdown</button>
          </div>
          <button className="btn btn-primary" onClick={save} disabled={saving}>Download .md</button>
        </div>
      </header>
      {status && <p role={status.ok ? "status" : "alert"}>{status.text}</p>}
      {view === "md" ? (
        md.isError ? (
          <p role="alert">Couldn't build the Markdown: {v(String(md.error))}</p>
        ) : (
          <pre className="ai-report-md" tabIndex={0} aria-label="Markdown report">{md.data ?? "Building…"}</pre>
        )
      ) : (
        <div className="ai-report-grid">
          <nav aria-label="Issues" className="ai-report-nav">
            <ol>
              {analysis.issues.map((it, i) => (
                <li key={i}>
                  <a href={`#ai-issue-${i}`} onClick={(e) => { e.preventDefault(); document.getElementById(`ai-issue-${i}`)?.scrollIntoView({ block: "start" }); }}>
                    <span className={`sev sev-${it.severity}`}>{SEVERITY[it.severity]}</span>
                    <span>{v(it.title)}</span>
                  </a>
                </li>
              ))}
            </ol>
          </nav>
          <div className="ai-report-body">
            <section className="ai-report-sec">
              <h3>Summary</h3>
              <AiClaims claims={analysis.summary} go={go} />
            </section>
            {analysis.issues.map((it, i) => (
              <article key={i} id={`ai-issue-${i}`} className="ai-report-issue" aria-labelledby={`ai-issue-${i}-t`}>
                <h3 id={`ai-issue-${i}-t`}>{i + 1}. {v(it.title)}</h3>
                <p className="text-sm">
                  <span className={`sev sev-${it.severity}`}>{SEVERITY[it.severity]}</span>{" "}
                  <span className="muted">{it.finding_id ? `engine finding ${v(it.finding_id)}` : "found by the AI in the evidence"}</span>
                </p>
                <Section title="Where it occurs" claims={it.where} go={go} />
                <Section title="Why it occurs" claims={it.why} go={go} />
                <Section title="Code flow" claims={it.flow} go={go} ordered />
                <Section title="How to fix" claims={it.fix} go={go} />
              </article>
            ))}
          </div>
        </div>
      )}
    </article>
  );
}

/** The report tab: the saved analysis for this dump, or a pointer back to where it is made. */
export function AiReportView({ dump, go, onRun }: { dump: string; go: (t: NavTarget) => void; onRun(): void }) {
  const st = useAiState(dump);
  const a = st.data?.analysis;
  if (st.isPending) return <p className="muted p-4">Loading…</p>;
  if (!a)
    return (
      <div className="ai-center">
        <p>No AI report for this dump yet.</p>
        <button className="btn btn-primary" onClick={onRun}>Go to AI analysis</button>
      </div>
    );
  return <AiReport analysis={a} go={go} />;
}
