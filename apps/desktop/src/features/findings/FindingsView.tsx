import { useState } from "react";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useFindings } from "../../ipc/queries";
import type { AiSuggestion, AiSuggestionKind, Finding, Severity } from "../../ipc/types";
import { inspect } from "../inspector/inspect";
import { Tag } from "../../ui/Tag";
import { useFindingStatus } from "../../state/findings";
import { AssessmentBadge, useAiFailed, useAiState } from "../ai/AssessmentBadge";
import { ExportDialog } from "../reports/ExportDialog";
import { CONFIDENCE_LABEL, filterFindings, SEVERITIES, SEVERITY_GLYPH, SEVERITY_LABEL, sortFindings, unfinished, type SortBy } from "./model";
import "./findings.css";

export const SeverityBadge = ({ s }: { s: Severity }) => (
  <span className={`sev sev-${s}`}>
    <span aria-hidden="true">{SEVERITY_GLYPH[s]}</span> {SEVERITY_LABEL[s]}
  </span>
);

const NO_DISMISSED: string[] = [];
const hex = (id: number) => `0x${id.toString(16)}`;

/** What an AI suggestion points at, in words; class names come from the dump. */
function target(s: AiSuggestionKind, cls?: string): string {
  const c = visibleText(cls ?? ("class" in s ? s.class : "")).text;
  switch (s.kind) {
    case "suspect_object": return cls ? `${c} (${hex(s.object_id)})` : `object ${hex(s.object_id)}`;
    case "suspect_class": return `instances of ${c}`;
    case "growing_collection": return cls ? `${c} (${hex(s.object_id)})` : `collection ${hex(s.object_id)}`;
    case "held_by_frame": return `${cls ? `${c} (${hex(s.object_id)})` : `object ${hex(s.object_id)}`} held by thread #${s.thread}, frame ${s.frame}`;
  }
}

function title(a: AiSuggestion): string {
  const c = a.confirmed;
  const extra = c.elements != null ? ` with ${c.elements.toLocaleString("en-US")} elements` : c.instances != null ? `: ${c.instances.toLocaleString("en-US")} objects` : "";
  return target(c.suggestion, c.class_name) + extra;
}

export function FindingsView({ dump, onOpen }: { dump: string; onOpen(f: Finding): void }) {
  const q = useFindings(dump);
  const ai = useAiState(dump).data;
  const aiFailed = useAiFailed(dump).data;
  const [by, setBy] = useState<SortBy>("severity");
  const [sev, setSev] = useState(() => new Set(SEVERITIES));
  const [text, setText] = useState("");
  const [exporting, setExporting] = useState(false);
  const dismissed = useFindingStatus((s) => s.dismissed[dump] ?? NO_DISMISSED);
  const setDismissed = useFindingStatus((s) => s.setDismissed);

  if (q.isError) return <div className="p-4" role="alert">Could not run the detectors: {visibleText(String(q.error)).text}</div>;
  if (!q.data) return <div className="p-4 muted" role="status">Running the detectors…</div>;
  const { findings, runs } = q.data;
  const suggested = ai?.suggestions ?? [];
  const rejected = ai?.rejected ?? [];
  const rows = sortFindings(filterFindings(findings, sev, text), by);
  const ran = runs.filter((r) => r.status === "ok").length;
  const notDone = unfinished(runs);
  const toggle = (s: Severity) => setSev((cur) => {
    const next = new Set(cur);
    if (!next.delete(s)) next.add(s);
    return next;
  });
  const head = (id: SortBy, label: string, num = false) => (
    <th scope="col" aria-sort={by === id ? (id === "title" ? "ascending" : "descending") : "none"} className={num ? "fd-num" : undefined}>
      <button className="fd-sort" onClick={() => setBy(id)}>
        {label}
        {by === id ? (id === "title" ? " ▲" : " ▼") : ""}
      </button>
    </th>
  );

  return (
    <div className="fd-view">
      <h1 className="sr-only">Findings</h1>
      <div className="fd-bar">
        <div role="group" aria-label="Show severities" className="fd-chips">
          {SEVERITIES.map((s) => (
            <button key={s} className="fd-chip" aria-pressed={sev.has(s)} onClick={() => toggle(s)}>
              <SeverityBadge s={s} /> <span className="muted">{findings.filter((f) => f.severity === s).length}</span>
            </button>
          ))}
        </div>
        <input type="search" aria-label="Filter findings" placeholder="Filter findings" value={text} onChange={(e) => setText(e.target.value)} />
        <button className="btn" onClick={() => setExporting(true)}>Export…</button>
      </div>
      <ExportDialog dump={dump} open={exporting} onClose={() => setExporting(false)} />
      {findings.length === 0 && suggested.length === 0 ? (
        <p className="p-4">No leaks found by the {ran} detector{ran === 1 ? "" : "s"} that ran.</p>
      ) : (
        <table className="fd-table">
          <caption className="sr-only">Findings, {rows.length} shown</caption>
          <thead>
            <tr>
              {head("severity", "Severity")}
              <th scope="col">Confidence</th>
              {head("title", "Title")}
              <th scope="col">Detector</th>
              {head("size", "Retained", true)}
              <th scope="col">Assessment</th>
              <th scope="col">Status</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((f) => {
              const title = visibleText(f.title_plain).text;
              const off = dismissed.includes(f.id);
              return (
                <tr key={f.id} className={off ? "fd-dismissed" : undefined}>
                  <td><SeverityBadge s={f.severity} /></td>
                  <td>{CONFIDENCE_LABEL[f.confidence] ?? "—"}</td>
                  <td><button className="fd-link" onClick={() => onOpen(f)}>{title}</button></td>
                  <td className="mono">{visibleText(f.detector).text}</td>
                  <td className="fd-num">{bytes(f.retained_bytes)}</td>
                  <td><AssessmentBadge detector={f.detector} assessment={ai?.assessments[f.id]} override={ai?.overrides[f.id]} failed={aiFailed?.[f.id]} compact /></td>
                  <td>
                    <select aria-label={`Status of ${title}`} value={off ? "dismissed" : "open"} onChange={(e) => setDismissed(dump, f.id, e.target.value === "dismissed")}>
                      <option value="open">Open</option>
                      <option value="dismissed">Dismissed</option>
                    </select>
                  </td>
                </tr>
              );
            })}
            {/* AI suggestions sit after every engine finding: the engine confirmed them, but did not find them. */}
            {suggested.map((a) => {
              const key = `ai:${JSON.stringify(a.confirmed.suggestion)}`;
              const name = title(a);
              const off = dismissed.includes(key);
              const s = a.confirmed.suggestion;
              return (
                <tr key={key} className={`fd-ai${off ? " fd-dismissed" : ""}`}>
                  <td className="muted">—</td>
                  <td>
                    {name}
                    {"object_id" in s && (
                      <button className="btn btn-ghost fd-inspect" onClick={() => inspect(s.object_id)}>Inspect<span className="sr-only"> {hex(s.object_id)}</span></button>
                    )}
                  </td>
                  <td><Tag kind="ai">Suggested by AI · confirmed by the engine</Tag></td>
                  <td className="fd-num">{bytes(a.confirmed.retained_bytes)}</td>
                  <td className="text-sm muted">{visibleText(`${a.connection} · ${a.model} · ${a.playbook}`).text}</td>
                  <td>
                    <select aria-label={`Status of ${name}`} value={off ? "dismissed" : "open"} onChange={(e) => setDismissed(dump, key, e.target.value === "dismissed")}>
                      <option value="open">Open</option>
                      <option value="dismissed">Dismissed</option>
                    </select>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {rejected.length > 0 && (
        <details className="fd-rejected">
          <summary>AI suggestions the engine rejected ({rejected.length})</summary>
          <ul>
            {rejected.map((r, i) => (
              <li key={i}>{target(r.suggestion)}: {visibleText(r.reason).text}</li>
            ))}
          </ul>
        </details>
      )}
      {findings.length > 0 && rows.length === 0 && <p className="p-4 muted">No finding matches these filters.</p>}
      {notDone && <p className="p-4" role="note">{notDone}</p>}
    </div>
  );
}
