import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useFrameDetail } from "../../ipc/queries";
import type { CodeSnippet, FrameView, ThreadStack } from "../../ipc/types";
import { usePrefs, type Mode, type StackOrder } from "../../state/prefs";
import { buildRows, foldKeyOf, type Row } from "./rows";
import { LocalsTable } from "./LocalsTable";
import { Code2, Variable } from "lucide-react";
import { Waiting } from "../../ui/Waiting";

const simple = (c: string) => c.slice(c.lastIndexOf(".") + 1);
const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
const safe = (s: string) => visibleText(s).text;

function label(r: Row, mode: Mode): string {
  if (r.kind === "fold") {
    const what = mode === "plain" ? "Java/library" : r.allJdk ? "JDK" : "library";
    return `${plural(r.count, what + " frame")}: ${r.label}`;
  }
  if (r.oom) return "Memory ran out here (OutOfMemoryError)";
  return mode === "plain" ? `${simple(r.frame.class_name)}.${r.frame.method}` : `${r.frame.class_name}.${r.frame.method}`;
}

const toggled = <T,>(set: Set<T>, k: T, to: boolean) => {
  const next = new Set(set);
  if (to) next.add(k);
  else next.delete(k);
  return next;
};

export function CallTree(props: {
  name: string;
  stack: ThreadStack;
  order: StackOrder;
  onOpenFrame(index: number): void;
  /** The open dump; locals expand into their fields only when it is known. */
  dump?: string | null;
  /** The thread's serial: with the dump, each of your frames opens into its code, named variables and sizes. */
  serial?: number;
  /** A frame index to open, and scroll to, on arrival. */
  initialOpen?: number;
}) {
  const { name, stack, order, onOpenFrame, dump = null, serial, initialOpen } = props;
  const mode = usePrefs((s) => s.mode);
  // A frame you arrive at must be visible, so the group that hides it starts open.
  const [openFolds, setOpenFolds] = useState<Set<string>>(() => {
    const k = initialOpen != null ? foldKeyOf(stack, initialOpen) : null;
    return new Set(k ? [k] : []);
  });
  const [openLocals, setOpenLocals] = useState<Set<number>>(() => new Set(initialOpen != null ? [initialOpen] : []));
  const rows = useMemo(() => buildRows(stack, { order, openFolds }), [stack, order, openFolds]);
  const [cur, setCur] = useState(0);
  const scroller = useRef<HTMLDivElement>(null);
  const wantFocus = useRef(false);
  const v = useVirtualizer({ count: rows.length, getScrollElement: () => scroller.current, estimateSize: () => 24, overscan: 8 });
  const tab = Math.min(cur, rows.length - 1);

  // The crash path runs from the last line of your code to the OOM frame, whichever way the stack is ordered.
  const spine = useMemo(() => {
    const a = rows.findIndex((r) => r.kind === "frame" && r.culprit);
    const b = rows.findIndex((r) => r.kind === "frame" && r.oom);
    return a < 0 || b < 0 ? null : [Math.min(a, b), Math.max(a, b)];
  }, [rows]);

  // Arriving at a frame (from a finding): bring it to the top once.
  const arrived = useRef(false);
  useEffect(() => {
    if (initialOpen == null || arrived.current) return;
    const at = rows.findIndex((r) => r.kind === "frame" && r.index === initialOpen);
    if (at < 0) return;
    arrived.current = true;
    setCur(at);
    v.scrollToIndex(at, { align: "start" });
  }, [initialOpen, rows, v]);

  // After a keyboard move, focus the target once the virtualiser has rendered it.
  useEffect(() => {
    if (!wantFocus.current) return;
    const el = scroller.current?.querySelector<HTMLElement>(`[data-i="${tab}"]`);
    if (el) {
      el.focus();
      wantFocus.current = false;
    }
  });

  const backtrace = !!dump && serial != null;
  const hasLocals = (r: Row) => r.kind === "frame" && (r.frame.locals.length > 0 || (backtrace && r.origin === "app"));
  const isOpen = (r: Row) => (r.kind === "fold" ? r.open : r.kind === "frame" && openLocals.has(r.index));
  const setOpen = (r: Row, to: boolean) => {
    if (r.kind === "fold") setOpenFolds((s) => toggled(s, r.key, to));
    else if (hasLocals(r)) setOpenLocals((s) => toggled(s, r.index, to));
  };
  const move = (to: number) => {
    const i = Math.max(0, Math.min(rows.length - 1, to));
    setCur(i);
    v.scrollToIndex(i);
    wantFocus.current = true;
  };

  function onKeyDown(e: KeyboardEvent) {
    const i = Number((e.target as HTMLElement).closest<HTMLElement>("[data-i]")?.dataset.i);
    const r = rows[i];
    if (!r) return;
    const expandable = r.kind === "fold" || hasLocals(r);
    let handled = true;
    switch (e.key) {
      case "ArrowDown": move(i + 1); break;
      case "ArrowUp": move(i - 1); break;
      case "Home": move(0); break;
      case "End": move(rows.length - 1); break;
      case "ArrowRight":
        if (expandable && !isOpen(r)) setOpen(r, true);
        else move(i + 1);
        break;
      case "ArrowLeft":
        if (expandable && isOpen(r)) setOpen(r, false);
        else if (r.kind === "frame" && r.depth === 1) move(rows.map((x) => x.kind).lastIndexOf("fold", i));
        break;
      case " ":
        if (expandable) setOpen(r, !isOpen(r));
        break;
      case "Enter":
        if (r.kind === "frame") onOpenFrame(r.index);
        else setOpen(r, !isOpen(r));
        break;
      default: {
        // shortcut: type-ahead matches the first letter only, add a short buffer if trees get long.
        handled = e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey;
        const hit = [...rows.keys()].map((n) => (i + 1 + n) % rows.length).find((n) => label(rows[n], mode).toLowerCase().startsWith(e.key.toLowerCase()));
        if (handled && hit !== undefined) move(hit);
      }
    }
    if (handled) e.preventDefault();
  }

  return (
    <div ref={scroller} role="tree" aria-label={`Call stack of ${safe(name)}`} className="th-tree" style={{ height: v.getTotalSize(), maxHeight: "70vh" }} onKeyDown={onKeyDown}>
      <div style={{ height: v.getTotalSize(), position: "relative" }}>
        {v.getVirtualItems().map((vi) => {
          const r = rows[vi.index];
          const expandable = r.kind === "fold" || hasLocals(r);
          const frame = r.kind === "frame" ? r : null;
          const onSpine = !!spine && vi.index >= spine[0] && vi.index <= spine[1];
          return (
            <div key={vi.key} role="none" data-index={vi.index} ref={v.measureElement} className="th-item" style={{ transform: `translateY(${vi.start}px)` }}>
              <div
                role="treeitem"
                data-i={vi.index}
                aria-level={frame ? frame.depth + 1 : 1}
                aria-expanded={expandable ? isOpen(r) : undefined}
                tabIndex={vi.index === tab ? 0 : -1}
                className={`th-node ${frame ? `o-${frame.origin}` : "fold"} ${onSpine ? "spine" : ""} ${frame?.oom ? "oom" : ""}`}
                style={{ paddingLeft: 8 + (frame?.depth ?? 0) * 16 }}
                onFocus={() => setCur(vi.index)}
                onClick={() => {
                  setCur(vi.index);
                  if (expandable) setOpen(r, !isOpen(r));
                }}
              >
                <div className="th-row">
                  <span className="th-dot" aria-hidden="true">
                    {r.kind === "fold" ? (r.open ? "⌄" : "›") : frame?.oom ? "◆" : frame?.culprit ? "◉" : "●"}
                  </span>
                  <span className={frame ? "mono th-name" : "th-name"} title={safe(label(r, mode))}>{safe(label(r, mode))}</span>
                  {frame?.culprit && <span className="th-tag">Last line of your code</span>}
                  {frame && frame.frame.locals.length > 0 && <span className="th-tag">{plural(frame.frame.locals.length, "local")}</span>}
                  {frame && frame.frame.retained_bytes != null && <span className="th-tag th-kept-tag">Kept alive {bytes(frame.frame.retained_bytes)}</span>}
                  {frame?.frame.source_file && (
                    <span
                      className="mono muted th-where"
                      onClick={(e) => {
                        e.stopPropagation();
                        onOpenFrame(frame.index);
                      }}
                    >
                      {safe(frame.frame.source_file)}
                      {frame.frame.line ? `:${frame.frame.line}` : ""}
                    </span>
                  )}
                </div>
                {frame && openLocals.has(frame.index) && (
                  <div onClick={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()}>
                    {backtrace ? (
                      <FramePanel dump={dump!} serial={serial!} index={frame.index} frame={frame.frame} mode={mode} onOpenFile={() => onOpenFrame(frame.index)} />
                    ) : (
                      <LocalsTable locals={frame.frame.locals_detail} mode={mode} dump={dump} />
                    )}
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

/**
 * One frame opened: the code where it stopped beside the values it held at that moment, each under its own label,
 * so code, values and the stack line above them never blur together. Narrow panes stack them.
 */
function FramePanel({ dump, serial, index, frame, mode, onOpenFile }: { dump: string; serial: number; index: number; frame: FrameView; mode: Mode; onOpenFile(): void }) {
  const d = useFrameDetail(dump, serial, index);
  return (
    <div className="th-frame">
      <div className="th-frame-grid">
        <section className="th-frame-code" aria-label="Code where it stopped">
          <p className="th-frame-h"><Code2 size={14} aria-hidden="true" /> Code where it stopped</p>
          {d.data?.code ? <CodeLines c={d.data.code} /> : d.data?.no_source ? <p className="muted th-nosrc">{d.data.no_source}</p> : d.isPending ? <p className="muted"><Waiting text="Loading code…" /></p> : null}
          <button className="btn btn-ghost th-openfile" onClick={onOpenFile}>Open file</button>
        </section>
        <section className="th-frame-values" aria-label="Values at that moment">
          <p className="th-frame-h"><Variable size={14} aria-hidden="true" /> Values at that moment</p>
          {frame.locals_detail.length > 0 ? (
            <LocalsTable locals={frame.locals_detail} mode={mode} dump={dump} names={d.data?.names} />
          ) : (
            <p className="muted text-sm">This frame holds no objects. Numbers and flags held directly by a method are not in heap dumps.</p>
          )}
        </section>
      </div>
    </div>
  );
}

function CodeLines({ c }: { c: CodeSnippet }) {
  return (
    // Focusable: long lines scroll sideways, and the keyboard must reach that too.
    <div className="th-code" tabIndex={0} aria-label={`Code around line ${c.at}`}>
      {c.stale && <p className="muted th-stale">This file changed after the dump was taken; lines may have moved.</p>}
      {c.lines.map((text, i) => {
        const n = c.first_line + i;
        return (
          <div key={n} className={`th-code-line mono ${n === c.at ? "at" : ""}`}>
            <span className="th-ln" aria-hidden={n !== c.at}>{n === c.at ? "► " : ""}</span>
            <span className="th-ln">{n}</span>
            <span className="th-src">{text}</span>
          </div>
        );
      })}
    </div>
  );
}
