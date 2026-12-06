import { useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { Frame } from "../../ipc/types";
import type { StackOrder } from "../../state/prefs";
import { useSelection } from "../../state/selection";
import { ThreadRow, type ThreadGroup } from "./ThreadRow";
import { sortGroups, type ThreadOrder } from "./waits";

// Case-insensitive over thread names and the rule-based summary, which names the class and method (the overview has no frames).
const matches = (g: ThreadGroup, q: string) => g.threads.some((t) => t.name.toLowerCase().includes(q)) || g.summary.toLowerCase().includes(q);

export function ThreadList(props: { groups: ThreadGroup[]; dump: string | null; order: StackOrder; onOpenFrame(f: Frame, thread: number, index: number): void; openFrame?: { serial: number; frame: number } }) {
  const { groups, dump, order, onOpenFrame, openFrame } = props;
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<ThreadOrder>("activity");
  const [flipped, setFlipped] = useState<Set<string>>(new Set());
  const scroller = useRef<HTMLDivElement>(null);
  const q = query.trim().toLowerCase();
  const shown = useMemo(() => sortGroups(q ? groups.filter((g) => matches(g, q)) : groups, sort), [groups, q, sort]);
  const names = useMemo(() => new Map(groups.flatMap((g) => g.threads.map((t) => [t.serial, t.name] as const))), [groups]);
  const v = useVirtualizer({ count: shown.length, getScrollElement: () => scroller.current, estimateSize: () => 36, getItemKey: (i) => shown[i].key, overscan: 6 });
  const isOpen = (g: ThreadGroup) => g.openByDefault !== flipped.has(g.key);
  // An owner link opens that thread's row and scrolls to it; the filter is cleared if it hid the row.
  const selectThread = (serial: number) => {
    const all = sortGroups(groups, sort);
    const g = all.find((x) => x.threads.some((t) => t.serial === serial));
    if (!g) return;
    useSelection.getState().select({ thread: serial });
    if (!isOpen(g)) setFlipped((s) => new Set(s).add(g.key));
    if (!shown.includes(g)) setQuery("");
    const at = (shown.includes(g) ? shown : all).indexOf(g);
    requestAnimationFrame(() => v.scrollToIndex(at, { align: "start" }));
  };

  return (
    <div className="th-list">
      <div className="th-bar">
        <input type="search" aria-label="Filter threads" placeholder="Filter by thread or activity" value={query} onChange={(e) => setQuery(e.target.value)} />
        <label className="muted">
          Order{" "}
          <select aria-label="Sort threads" value={sort} onChange={(e) => setSort(e.target.value as ThreadOrder)}>
            <option value="activity">Activity</option>
            <option value="memory">Memory</option>
          </select>
        </label>
        <span data-testid="thread-count" className="muted" aria-live="polite">{`${shown.length} of ${groups.length} groups shown`}</span>
      </div>
      <div ref={scroller} data-testid="thread-scroll" className="th-scroll">
        {shown.length === 0 && <p className="muted th-empty">No thread matches this filter.</p>}
        <div style={{ height: v.getTotalSize(), position: "relative" }}>
          {v.getVirtualItems().map((vi) => {
            const g = shown[vi.index];
            return (
              <div key={g.key} data-index={vi.index} ref={v.measureElement} className="th-item" style={{ transform: `translateY(${vi.start}px)` }}>
                <ThreadRow
                  group={g}
                  open={isOpen(g)}
                  dump={dump}
                  order={order}
                  onOpenFrame={onOpenFrame}
                  openFrame={openFrame && g.threads.some((t) => t.serial === openFrame.serial) ? openFrame.frame : undefined}
                  ownerName={(s) => names.get(s) ?? null}
                  onSelectThread={selectThread}
                  onToggle={() => {
                    useSelection.getState().select({ thread: g.rep.serial });
                    setFlipped((s) => {
                      const next = new Set(s);
                      if (!next.delete(g.key)) next.add(g.key);
                      return next;
                    });
                  }}
                />
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
