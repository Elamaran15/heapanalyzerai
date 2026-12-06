import { useMemo, useState } from "react";
import { useThreads, useThreadsAfterRetention, useThreadStackChunks } from "../../ipc/queries";
import type { Frame, ThreadOverview } from "../../ipc/types";
import { usePrefs } from "../../state/prefs";
import type { ThreadGroup } from "./ThreadRow";
import { ThreadList } from "./ThreadList";
import { FlowMap } from "./flow/FlowMap";
import { FlowTable } from "./flow/FlowTable";
import { prefixTree } from "./flow/layout";
import { groupKey } from "./waits";
import "./threads.css";

/** `focus` (a thread tab) narrows the list to that thread's group, opened. */
/** `focusFrame`: that frame of the focused thread opens on arrival (a finding's "Show in backtrace"). */
export function ThreadsView({ dump, onOpenFrame, focus, focusFrame }: { dump: string | null; onOpenFrame(f: Frame, thread: number, index: number): void; focus?: number; focusFrame?: number }) {
  const q = useThreads(dump);
  useThreadsAfterRetention(dump);
  const { mode, stackOrder } = usePrefs();
  const threads = q.data;
  const groups = useMemo<ThreadGroup[]>(() => {
    const byKey = new Map<string, ThreadOverview[]>();
    for (const t of threads ?? []) {
      const key = groupKey(t);
      byKey.set(key, [...(byKey.get(key) ?? []), t]);
    }
    return [...byKey.entries()]
      .map(([key, list]): ThreadGroup => {
        const rep = list.find((t) => t.frame_count) ?? list[0];
        const { activity } = rep;
        const title = list.length === 1 ? rep.name : activity.kind === "jvm" ? "JVM threads" : rep.pool_key;
        const focused = focus != null && list.some((t) => t.serial === focus);
        return { key, threads: list, rep, activity, title, summary: mode === "plain" ? rep.plain_summary : rep.summary, openByDefault: activity.kind === "crashed" || focused };
      })
      .filter((g) => focus == null || g.threads.some((t) => t.serial === focus))
      .sort((a, b) => +(b.activity.kind === "crashed") - +(a.activity.kind === "crashed"));
  }, [threads, mode, focus]);

  const [view, setView] = useState<"list" | "flow">("list");
  const [table, setTable] = useState(false);
  // One stack per distinct stack_hash; only fetched once the flow map is opened.
  const reps = useMemo(() => (view === "flow" ? [...new Map((threads ?? []).filter((t) => t.frame_count).map((t) => [t.stack_hash, t.serial])).values()] : []), [view, threads]);
  const chunks = useThreadStackChunks(dump, reps);
  const done = chunks.flatMap((c) => c.data ?? []);
  const failed = chunks.filter((c) => c.isError).length;
  const nodes = useMemo(
    () => (view === "flow" && threads ? prefixTree(threads, new Map(done.map((d) => [d.serial, d]))) : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [view, threads, done.length],
  );

  if (q.isError) return <div className="p-4" role="alert">Could not read the threads: {String(q.error)}</div>;
  if (!threads) return <div className="p-4 muted">Loading threads…</div>;
  return (
    <div className="th-view">
      <h1 className="sr-only">Threads</h1>
      <div className="th-bar">
        <button aria-pressed={view === "list"} onClick={() => setView("list")}>List</button>
        <button aria-pressed={view === "flow"} onClick={() => setView("flow")}>Flow map</button>
        {view === "flow" && <button aria-pressed={table} onClick={() => setTable(!table)}>{table ? "Show as map" : "Show as table"}</button>}
      </div>
      {view === "list" ? (
        <ThreadList groups={groups} dump={dump} order={stackOrder} onOpenFrame={onOpenFrame} openFrame={focus != null && focusFrame != null ? { serial: focus, frame: focusFrame } : undefined} />
      ) : (
        <div className="th-scroll">
          {done.length < reps.length && <p className="muted p-4" role="status">{failed ? `Could not read ${reps.length - done.length} stacks; the rest are shown.` : `Loading ${reps.length - done.length} more stacks…`}</p>}
          {table ? <FlowTable nodes={nodes} /> : <FlowMap nodes={nodes} onOpenFrame={onOpenFrame} />}
        </div>
      )}
    </div>
  );
}
