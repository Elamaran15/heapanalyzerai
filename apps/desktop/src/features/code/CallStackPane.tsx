import { useEffect, useMemo, useState } from "react";
import { Layers } from "lucide-react";
import { visibleText } from "../../ipc/escape";
import { threadLabel } from "../threads/threadLabel";
import type { ThreadStack } from "../../ipc/types";
import { useSelection } from "../../state/selection";
import { buildRows, foldKeyOf } from "../threads/rows";

const safe = (s: string) => visibleText(s).text;
/** `a.b.Outer$Inner` -> ["a.b", "Outer$Inner"]; a generated lambda keeps its owner's name, not its `$2048+0x…` suffix. */
const splitClass = (name: string): [string, string] => {
  const dot = name.lastIndexOf(".");
  const short = name.slice(dot + 1).replace(/(\$\$Lambda)\$.*$/, "$1");
  return [dot < 0 ? "" : name.slice(0, dot), short];
};

// shortcut: renders every row (no virtualiser), fine for real stacks of a few hundred frames; window it if that grows.
export function CallStackPane({ thread, stack, current }: { thread: { serial: number; name: string } | undefined; stack: ThreadStack | undefined; current: number | undefined }) {
  const [openFolds, setOpenFolds] = useState<Set<string>>(new Set());
  const [stop, setStop] = useState<string | null>(null);
  // Fold keys are positions, so they mean nothing on another thread.
  useEffect(() => {
    setOpenFolds(new Set());
    setStop(null);
  }, [thread?.serial]);
  // An outside selection change moves the tab stop to the new frame, opening the group that hides it.
  useEffect(() => {
    setStop(null);
    const k = stack && current != null ? foldKeyOf(stack, current) : null;
    if (k) setOpenFolds((s) => (s.has(k) ? s : new Set(s).add(k)));
  }, [current, stack]);
  const rows = useMemo(() => (stack ? buildRows(stack, { order: "newest", openFolds }) : []), [stack, openFolds]);
  const idOf = (r: (typeof rows)[number]) => (r.kind === "fold" ? r.key : `f${r.index}`);
  const wanted = stop ?? (current != null ? `f${current}` : null);
  // A target hidden in a fold (or gone) falls back to the first row, so there is always one tab stop.
  const stopId = rows.some((r) => idOf(r) === wanted) ? wanted : rows[0] && idOf(rows[0]);
  return (
    <section aria-label="Call stack" className="pane pane-stack">
      <h2 className="pane-head">
        <Layers size={14} className="pane-icon" aria-hidden="true" />
        <span className="pane-title">Call stack</span>
        {thread && <span className="pane-sub">{threadLabel(thread)}</span>}
        {stack && <span className="pane-count">{stack.frames.length} frames</span>}
      </h2>
      {!thread || !stack || rows.length === 0 ? (
        <p className="text-sm muted p-2">No call stack to show. Open a frame from Threads.</p>
      ) : (
        <ul
          className="pane-body mono text-xs flex flex-col"
          onKeyDown={(e) => {
            const d = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
            if (!d) return;
            const all = [...e.currentTarget.querySelectorAll<HTMLElement>("button")];
            all[all.indexOf(e.target as HTMLElement) + d]?.focus();
            e.preventDefault();
          }}
        >
          {rows.map((r) => {
            const id = idOf(r);
            const tab = id === stopId ? 0 : -1;
            return (
            <li key={id}>
            {r.kind === "fold" ? (
              <button
                tabIndex={tab}
                onFocus={() => setStop(id)}
                className="frame-row muted"
                aria-expanded={r.open}
                onClick={() => setOpenFolds((s) => {
                    const n = new Set(s);
                    if (!n.delete(r.key)) n.add(r.key);
                    return n;
                  })}
              >
                {r.open ? "⌄" : "›"} {r.count} {r.allJdk ? "JDK" : "library"} frames: {r.label}
              </button>
            ) : (
              <button
                tabIndex={tab}
                onFocus={() => setStop(id)}
                className={`frame-row ${r.origin === "app" ? "app" : "muted"} ${r.oom ? "marked" : ""}`}
                style={{ paddingLeft: 8 + r.depth * 16 }}
                aria-current={r.index === current ? "true" : undefined}
                onClick={() => {
                  const f = r.frame;
                  useSelection.getState().select({ thread: thread.serial, frame: r.index, file: f.class_name, ...(f.line ? { line: f.line } : {}) });
                }}
              >
                {(() => {
                  // One line a reader scans (Class.method:line), the package below it, the full name on hover.
                  const [pkg, cls] = splitClass(safe(r.frame.class_name));
                  const line = r.frame.line ? `:${r.frame.line}` : "";
                  const where = r.frame.source_file ? `${safe(r.frame.source_file)}${line}` : "";
                  return (
                    <span className="cs-name" title={`${safe(r.frame.class_name)}.${safe(r.frame.method)}${where ? `\n${where}` : ""}`}>
                      <span className="cs-line">
                        <span data-col="class" className="cs-class">{cls}</span>
                        <span data-col="method" className="cs-method">{safe(`.${r.frame.method}`)}</span>
                        {line && <span className="cs-where muted">{line}</span>}
                      </span>
                      {pkg && <span className="cs-pkg muted">{pkg}</span>}
                    </span>
                  );
                })()}
              </button>
            )}
            </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
