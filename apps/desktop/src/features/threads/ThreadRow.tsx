import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useThreadStack } from "../../ipc/queries";
import type { Activity, Frame, ThreadOverview } from "../../ipc/types";
import type { StackOrder } from "../../state/prefs";
import { CallTree } from "./CallTree";
import { threadLabel } from "./threadLabel";
import { StackStrip } from "./StackStrip";
import { keptOf, waitText } from "./waits";

/** Threads that share a stack (or are all JVM housekeeping) shown as one row. */
export interface ThreadGroup {
  key: string;
  threads: ThreadOverview[];
  /** The thread whose stack the row draws: the first one that has frames. */
  rep: ThreadOverview;
  activity: Activity;
  summary: string;
  title: string;
  openByDefault: boolean;
}

const GLYPH: Record<Activity["kind"], string> = {
  crashed: "▲", allocating: "▲", waiting_db: "⛁", waiting_network: "⇄", idle_pool: "⏸", waiting_lock: "⏸",
  blocked: "⛔", sleeping: "☾", running: "▶", jvm: "⚙", unknown: "•",
};
const safe = (s: string) => visibleText(s).text;
const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;

/** Frames are fetched when the row opens; the overview carries only counts. */
function Stack({ dump, g, order, onOpenFrame, openFrame }: { dump: string | null; g: ThreadGroup; order: StackOrder; onOpenFrame(frame: Frame, thread: number, index: number): void; openFrame?: number }) {
  const q = useThreadStack(dump, g.rep.serial);
  if (q.isError) return <p role="alert">Could not read this stack: {safe(String(q.error))}</p>;
  if (!q.data) return <p className="muted">Loading stack…</p>;
  const { frames } = q.data;
  return (
    <>
      <p className="muted th-hint">Read {order === "entry" ? "top to bottom: how the thread got to where it is now" : "from the newest call down to the thread entry point"}. The activity is inferred by a fixed rule, not AI.</p>
      <CallTree name={g.rep.name} stack={q.data} order={order} dump={dump} serial={g.rep.serial} initialOpen={openFrame} onOpenFrame={(i) => onOpenFrame(frames[i], g.rep.serial, i)} />
    </>
  );
}

export function ThreadRow(props: {
  group: ThreadGroup;
  dump: string | null;
  open: boolean;
  onToggle(): void;
  order: StackOrder;
  onOpenFrame(frame: Frame, thread: number, index: number): void;
  /** The listed name of a thread serial, or null when it isn't listed. */
  ownerName?(serial: number): string | null;
  onSelectThread?(serial: number): void;
  /** A frame to open on arrival. */
  openFrame?: number;
}) {
  const { group: g, dump, open, onToggle, order, onOpenFrame, ownerName = () => null, onSelectThread, openFrame } = props;
  const n = g.threads.length;
  const { frame_count: frames, locals_count: locals, waiting_on: wait } = g.rep;
  const kept = keptOf(g);
  const waiters = g.threads.reduce((a, t) => a + t.waiters, 0);
  const meta = [frames ? `${plural(frames, "frame")}${locals ? `, ${plural(locals, "local")}` : ""}` : "", kept != null ? `${bytes(kept)} kept alive` : ""].filter(Boolean).join(" · ");
  const owner = wait?.owner_serial != null ? ownerName(wait.owner_serial) : null;
  const w = wait ? waitText(wait, owner) : null;
  return (
    <div data-testid="thread-group" className={`th-group ${g.activity.kind === "crashed" ? "crashed" : ""}`}>
      <button className="th-head" aria-expanded={open} onClick={onToggle}>
        <span aria-hidden="true">{open ? "⌄" : "›"}</span>
        <span aria-hidden="true" className="th-glyph">{GLYPH[g.activity.kind]}</span>
        <span className="th-title" title={safe(g.title)}>{safe(g.title)}</span>
        {n > 1 && <span className="th-count">{g.activity.kind === "jvm" ? `${n} threads` : `${n} threads, same stack`}</span>}
        <span className="th-summary" title={frames ? g.summary : "No stack recorded"}>{frames ? g.summary : "No stack recorded"}</span>
        <StackStrip strip={g.rep.strip} />
        {g.threads.some((t) => t.deadlocked) && <span data-testid="thread-deadlock" className="th-badge">Deadlock</span>}
        <span className="th-meta muted" title={meta}>{meta}</span>
      </button>
      {open && (
        <div className="th-body">
          {w && (
            <p data-testid="thread-wait" className="th-wait">
              {w.before}
              {w.owner != null && wait?.owner_serial != null && (
                <button className="btn btn-ghost th-owner" onClick={() => onSelectThread?.(wait.owner_serial!)}>{safe(w.owner)}</button>
              )}
              {w.after}
            </p>
          )}
          {waiters > 0 && <p className="th-wait muted">{plural(waiters, "thread")} wait on {n > 1 ? "these threads" : "this thread"}</p>}
          {n > 1 && (
            <ul className="th-names">
              {g.threads.map((t) => (
                <li key={t.serial}>
                  {threadLabel(t)}
                  {t.frame_count === 0 && <span className="muted"> &ndash; No stack recorded</span>}
                </li>
              ))}
            </ul>
          )}
          {frames === 0 ? <p className="muted">No stack recorded</p> : <Stack dump={dump} g={g} order={order} onOpenFrame={onOpenFrame} openFrame={openFrame} />}
        </div>
      )}
    </div>
  );
}
