import { useEffect, useState } from "react";
import { visibleText } from "../ipc/escape";
import type { Progress as ProgressEvent } from "../ipc/api";

const LABEL: Record<ProgressEvent["stage"], string> = {
  checking: "Checking file",
  extracting: "Extracting archive",
  hashing: "Hashing",
  reading: "Reading dump",
  indexing: "Indexing objects",
  threads: "Reading threads",
  sizes: "Sizing objects",
  retention: "Working out what each object keeps alive",
  detectors: "Running leak detectors",
  background: "Loading the full heap",
  background_failed: "Could not load the full heap",
  done: "Done",
};

function Elapsed() {
  const [s, setS] = useState(0);
  useEffect(() => {
    const t = setInterval(() => setS((x) => x + 1), 1000);
    return () => clearInterval(t);
  }, []);
  return <>{s >= 60 ? `${Math.floor(s / 60)} min ${s % 60} s` : `${s} s`}</>;
}

// A tick of the running stage replaces it: one row per stage, not one per event.
export function addProgress(seen: ProgressEvent[], p: ProgressEvent): ProgressEvent[] {
  const prev = seen[seen.length - 1];
  if (!prev || prev.stage !== p.stage) return [...seen, p];
  return [...seen.slice(0, -1), { ...p, early_signal: p.early_signal ?? prev.early_signal }];
}

// Stages seen so far (the last one is running). No stages yet means the engine has not reported any:
// show one indeterminate "Reading dump".
export function Progress({ seen, onCancel }: { seen: ProgressEvent[]; onCancel: () => void }) {
  const stages = seen.length ? seen : [{ stage: "reading" as const }];
  const last = seen[seen.length - 1];
  const pct = last && last.total > 1 ? Math.min(100, Math.round((last.done / last.total) * 100)) : null;
  const note = [...seen].reverse().find((s) => s.early_signal)?.early_signal?.text;
  return (
    <div role="status" aria-label="Opening heap dump" className="max-w-xl mx-auto mt-8 px-4">
      <h1 className="text-xl font-semibold mb-4">Opening your heap dump</h1>
      <ol className="flex flex-col gap-1 text-sm">
        {stages.map((s, i) => {
          const running = i === stages.length - 1;
          return (
            <li key={i} aria-current={running ? "step" : undefined} className={running ? "" : "muted"}>
              <span aria-hidden="true">{running ? "…" : "✓"}</span> {LABEL[s.stage] ?? visibleText(String(s.stage)).text}
            </li>
          );
        })}
      </ol>
      <div className="mt-4 h-1 rounded overflow-hidden" style={{ background: "var(--border)" }} {...(pct == null ? { "aria-hidden": true } : { role: "progressbar", "aria-label": "Opening progress", "aria-valuenow": pct, "aria-valuemin": 0, "aria-valuemax": 100 })}>
        <div className={pct == null ? "h-full w-1/3 motion-safe:animate-pulse" : "h-full"} style={{ background: "var(--you)", ...(pct != null && { width: `${pct}%` }) }} />
      </div>
      <p className="mt-3 text-sm muted">
        <Elapsed /> so far. The story opens once the leak detectors have run, so nothing in it is half-ready.
      </p>
      {note && <p className="mt-4 text-sm">{visibleText(note).text}</p>}
      <button className="btn mt-4" onClick={onCancel}>Cancel</button>
    </div>
  );
}
