import { useRef, useState, type KeyboardEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { NavTarget } from "../../app/router";
import { api } from "../../ipc/api";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useFindings } from "../../ipc/queries";
import type { AiLabel, Citation, Finding } from "../../ipc/types";
import { AiWhy, AssessmentBadge, LABEL_TEXT, useAiFailed, useAiState } from "../ai/AssessmentBadge";
import { inspect } from "../inspector/ObjectInspector";
import { SeverityBadge } from "./FindingsView";
import { CONFIDENCE_LABEL, routeText } from "./model";
import { Retention } from "./RetentionGraph";
import "./findings.css";

type FrameCite = Extract<Citation, { kind: "frame" }>;
export interface FindingActions {
  onFrame(c: FrameCite): void;
  /** Opens the thread at that frame, with its code, variables and sizes. */
  onBacktrace(c: FrameCite): void;
  onThread(serial: number): void;
  onClass(className: string): void;
  /** Opens the source file of a class on the Code page. */
  onSource(className: string): void;
}

const TABS = ["Story", "Evidence", "Code", "Retention", "Values", "Fix"] as const;
type TabName = (typeof TABS)[number];
const v = (s: string) => visibleText(s).text;
const hex = (id: number) => `0x${id.toString(16)}`;
const frameText = (c: FrameCite) => `${v(c.class_name)}.${v(c.method)}${c.line != null ? `:${c.line}` : ""}`;

export function FindingDetail({ dump, id, heapBytes, go, ...actions }: { dump: string; id: string; heapBytes: number; go: (t: NavTarget) => void } & FindingActions) {
  const q = useFindings(dump);
  const [tab, setTab] = useState<TabName>("Story");
  const list = useRef<HTMLDivElement>(null);
  if (q.isError) return <div className="p-4" role="alert">Could not run the detectors: {v(String(q.error))}</div>;
  if (!q.data) return <div className="p-4 muted" role="status">Loading the finding…</div>;
  const f = q.data.findings.find((x) => x.id === id);
  if (!f) return <div className="p-4">This finding is not in the current dump.</div>;

  const pick = (t: TabName) => {
    setTab(t);
    list.current?.querySelector<HTMLElement>(`#fd-tab-${t}`)?.focus();
  };
  const onKey = (e: KeyboardEvent) => {
    const i = TABS.indexOf(tab);
    const to = { ArrowRight: TABS[(i + 1) % TABS.length], ArrowLeft: TABS[(i + TABS.length - 1) % TABS.length], Home: TABS[0], End: TABS[TABS.length - 1] }[e.key];
    if (!to) return;
    e.preventDefault();
    pick(to);
  };

  return (
    <div className="fd-detail">
      <h1 className="fd-h1">
        <SeverityBadge s={f.severity} /> {v(f.title_plain)}
      </h1>
      <p className="fd-confidence">
        Confidence: {CONFIDENCE_LABEL[f.confidence] ?? "—"}. <span className="muted">{f.confidence_why}</span>
      </p>
      <AiAssessment f={f} dump={dump} go={go} />
      <div role="tablist" aria-label="Finding detail" className="fd-tabs" ref={list} onKeyDown={onKey}>
        {TABS.map((t) => (
          <button key={t} role="tab" id={`fd-tab-${t}`} aria-selected={tab === t} aria-controls={`fd-panel-${t}`} tabIndex={tab === t ? 0 : -1} onClick={() => setTab(t)}>
            {t}
          </button>
        ))}
      </div>
      <div role="tabpanel" id={`fd-panel-${tab}`} aria-labelledby={`fd-tab-${tab}`} tabIndex={0} className="fd-panel">
        <Panel tab={tab} f={f} dump={dump} heapBytes={heapBytes} actions={actions} />
      </div>
    </div>
  );
}

function AiAssessment({ f, dump, go }: { f: Finding; dump: string; go: (t: NavTarget) => void }) {
  const qc = useQueryClient();
  const ai = useAiState(dump).data;
  const [error, setError] = useState<string | null>(null);
  const a = ai?.assessments[f.id];
  const failed = useAiFailed(dump).data?.[f.id];
  if (f.detector !== "crash-site" && !a && !failed) return null;
  const override = ai?.overrides[f.id];
  const set = (label: AiLabel | null) =>
    api.aiOverride(f.id, label).then((s) => {
      setError(null);
      qc.setQueryData(["ai-state", dump], s);
    }, (e) => setError(String(e)));
  return (
    <section aria-label="AI assessment" className="fd-ai px-4">
      <AssessmentBadge detector={f.detector} assessment={a} override={override} failed={failed} />
      {a && f.detector !== "crash-site" && (
        <>
          <label className="flex gap-2 items-center mt-2">
            Your assessment
            <select value={override ?? ""} onChange={(e) => set((e.target.value || null) as AiLabel | null)}>
              <option value="">Use AI's</option>
              {(Object.keys(LABEL_TEXT) as AiLabel[]).map((l) => <option key={l} value={l}>{LABEL_TEXT[l]}</option>)}
            </select>
          </label>
          {error && <p role="alert">{error}</p>}
          <AiWhy a={a} go={go} />
        </>
      )}
    </section>
  );
}

function Panel({ tab, f, dump, heapBytes, actions }: { tab: TabName; f: Finding; dump: string; heapBytes: number; actions: FindingActions }) {
  const objects = f.evidence.filter((c) => c.kind === "object");
  const frames = f.evidence.filter((c): c is FrameCite => c.kind === "frame");
  const fields = f.evidence.filter((c): c is Extract<Citation, { kind: "field" }> => c.kind === "field");
  switch (tab) {
    case "Story":
      return (
        <>
          <p>{v(f.title_plain)}</p>
          {frames.map((c, i) => (
            <button key={i} className="btn btn-primary fd-backtrace" onClick={() => actions.onBacktrace(c)}>Show in backtrace: {frameText(c)}</button>
          ))}
          <details>
            <summary>Technical</summary>
            <p className="mono">{v(f.title_expert)}</p>
          </details>
          <dl className="fd-facts">
            <dt>Severity</dt>
            <dd><SeverityBadge s={f.severity} /></dd>
            <dt>Retained</dt>
            <dd>{bytes(f.retained_bytes)}</dd>
            <dt>Share of the heap</dt>
            <dd>{heapBytes > 0 ? `${((100 * f.retained_bytes) / heapBytes).toFixed(1)}%` : "unknown"}</dd>
          </dl>
        </>
      );
    case "Evidence":
      return (
        <ul className="fd-evidence">
          {f.evidence.map((c, i) => (
            <li key={i}>
              <Evidence c={c} actions={actions} />
            </li>
          ))}
        </ul>
      );
    case "Code":
      return frames.length || fields.length ? (
        <ul className="fd-evidence">
          {frames.map((c, i) => (
            <li key={i}>
              <button className="fd-link" onClick={() => actions.onFrame(c)}>Show in Code: {frameText(c)}</button>{" "}
              <button className="fd-link" onClick={() => actions.onBacktrace(c)}>Show in backtrace</button>
            </li>
          ))}
          {fields.map((c, i) => (
            <li key={`f${i}`}>
              {/* Nested classes live in the outer class's file. */}
              <button className="fd-link" onClick={() => actions.onSource(c.class_name.split("$")[0])}>Show in Code: {v(c.class_name)}.{v(c.field)}</button>
            </li>
          ))}
        </ul>
      ) : (
        <p>This finding has no code location: it points at objects, not at a line or field in your code. Use Retention to see what holds them.</p>
      );
    case "Retention":
      return objects[0] ? <Retention key={objects[0].id} dump={dump} objectId={objects[0].id} /> : <p>No single object to trace.</p>;
    case "Values":
      // Values are only shown in the inspector, where masking and audited reveal apply.
      return objects.length ? (
        <ul className="fd-evidence">
          {objects.map((c) => (
            <li key={c.id}>
              <span className="mono">{v(c.class_name)}</span> <button className="fd-chip" onClick={() => inspect(c.id)}>Inspect {hex(c.id)}</button>
            </li>
          ))}
        </ul>
      ) : (
        <p>This finding cites no objects.</p>
      );
    case "Fix":
      return (
        <>
          <p>{f.fix.summary}</p>
          <ol>
            {f.fix.steps.map((s, i) => <li key={i}>{s}</li>)}
          </ol>
          <h2 className="fd-h2">Before</h2>
          <pre className="fd-code" tabIndex={0} aria-label="Code before the fix">{f.fix.before}</pre>
          <h2 className="fd-h2">After</h2>
          <pre className="fd-code" tabIndex={0} aria-label="Code after the fix">{f.fix.after}</pre>
        </>
      );
  }
}

function Evidence({ c, actions }: { c: Citation; actions: FindingActions }) {
  const size = (n: number | null) => (n != null ? `, ${bytes(n)} retained` : "");
  switch (c.kind) {
    case "object":
      return <>Object <span className="mono">{v(c.class_name)}</span>{size(c.retained_bytes)} <button className="fd-chip" onClick={() => inspect(c.id)}>Inspect {hex(c.id)}</button></>;
    case "class":
      return <>Class <span className="mono">{v(c.class_name)}</span>, {c.instances.toLocaleString("en-US")} instances{size(c.retained_bytes)} <button className="fd-chip" onClick={() => actions.onClass(c.class_name)}>Show {v(c.class_name)} in Memory</button></>;
    case "frame":
      return <>Frame <span className="mono">{frameText(c)}</span> on thread {c.thread_serial} <button className="fd-chip" onClick={() => actions.onFrame(c)}>Show {frameText(c)} in Code</button></>;
    case "thread":
      return <>Thread {c.thread_serial} <button className="fd-chip" onClick={() => actions.onThread(c.thread_serial)}>Open thread {c.thread_serial}</button></>;
    case "field":
      return <>{c.is_static ? "Static" : "Instance"} field <span className="mono">{v(c.class_name)}.{v(c.field)}</span></>;
    case "count":
      return <>{v(c.label)}: {c.value.toLocaleString("en-US")}</>;
    case "route":
      return <>Held through <span className="mono">{routeText(c)}</span></>;
  }
}
