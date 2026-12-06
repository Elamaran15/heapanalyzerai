import { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { flexRender, rowSortingFeature, tableFeatures, useTable, type ColumnDef, type SortingState } from "@tanstack/react-table";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useHistogramPages } from "../../ipc/queries";
import type { HistogramRow } from "../../ipc/types";
import { useMemoryView } from "../../state/memory";
import { DominatorTree } from "./DominatorTree";
import "./memory.css";

const PAGE = 200;
const features = tableFeatures({ rowSortingFeature });
const columns: ColumnDef<typeof features, HistogramRow>[] = [
  { id: "name", accessorKey: "class_name", header: "Class", sortDescFirst: false },
  { id: "objects", accessorKey: "objects", header: "Objects", sortDescFirst: true },
  { id: "shallow", accessorKey: "shallow_bytes", header: "Shallow size", sortDescFirst: true },
];

export function HistogramView({ dump, heapBytes = 0 }: { dump: string | null; heapBytes?: number }) {
  const { filter, setFilter, pane, setPane } = useMemoryView();
  const [rollup, setRollup] = useState<"class" | "package">("class");
  const [sorting, setSorting] = useState<SortingState>([{ id: "shallow", desc: true }]);
  const scroller = useRef<HTMLDivElement>(null);
  // The visible rows, settled for 100 ms and tagged with the query they were measured under, so a stale span never meets a new query.
  const [seen, setSeen] = useState<{ q: unknown; first: number; last: number } | null>(null);
  const [total, setTotal] = useState(0);

  // manualSorting: the engine sorts; the table only owns header state and the sort cycle.
  const table = useTable({ features, data: [], columns, state: { sorting }, onSortingChange: setSorting, manualSorting: true, enableSortingRemoval: false });
  const s = sorting[0];
  const q = useMemo(() => ({ filter: filter.trim() || undefined, sort: { by: s.id === "name" ? ("name" as const) : s.id === "objects" ? ("objects" as const) : ("shallow" as const), desc: s.desc }, rollup }), [filter, s, rollup]);

  // Page 0 always loads: it carries the totals.
  const pages = useMemo(() => {
    const span = seen?.q === q ? seen : { first: 0, last: 0 };
    const from = Math.floor(span.first / PAGE);
    const to = Math.floor(span.last / PAGE);
    return [...new Set([0, ...Array.from({ length: to - from + 1 }, (_, i) => from + i)])];
  }, [seen, q]);
  const results = useHistogramPages(dump, q, pages, PAGE);
  const head = results[0].data;
  // Keep the last known total so the scrollbar does not collapse while a new query loads.
  useEffect(() => {
    if (head) setTotal(head.total_rows);
  }, [head]);
  const rowAt = (i: number) => results[pages.indexOf(Math.floor(i / PAGE))]?.data?.rows[i % PAGE];

  const v = useVirtualizer({ count: total, getScrollElement: () => scroller.current, estimateSize: () => 28, overscan: 10 });
  const items = v.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items[items.length - 1]?.index ?? 0;
  useEffect(() => {
    const t = setTimeout(() => setSeen({ q, first, last }), 100);
    return () => clearTimeout(t);
  }, [q, first, last]);
  useEffect(() => v.scrollToOffset(0), [q]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="mem-view">
      <div className="mem-bar">
        <div role="group" aria-label="Memory view" className="mem-tabs">
          <button aria-pressed={pane === "classes"} onClick={() => setPane("classes")}>Classes</button>
          <button aria-pressed={pane === "dominators"} onClick={() => setPane("dominators")}>Dominator tree</button>
        </div>
        {pane === "classes" && <>
        <input type="search" aria-label="Filter classes" placeholder="Filter classes" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <button className="btn" aria-pressed={rollup === "package"} onClick={() => setRollup(rollup === "class" ? "package" : "class")}>
          Group by package
        </button>
        <span data-testid="mem-count" className="muted" aria-live="polite">
          {head ? `${head.total_rows.toLocaleString("en-US")} ${rollup === "package" ? "packages" : "classes with objects"}, ${bytes(head.total_bytes)}` : "Loading…"}
        </span>
        </>}
      </div>
      {pane === "dominators" ? <DominatorTree dump={dump} heapBytes={heapBytes} /> : (
      <div role="table" aria-label="Class histogram" aria-rowcount={total + 1} aria-colcount={3} className="mem-grid">
        {table.getHeaderGroups().map((g) => (
          <div role="rowgroup" key={g.id} style={{ display: "contents" }}>
          <div role="row" aria-rowindex={1} className="mem-row mem-head">
            {g.headers.map((h) => {
              const dir = h.column.getIsSorted();
              return (
                <div role="columnheader" key={h.id} className={h.id === "name" ? "" : "mem-num"} aria-sort={dir === "asc" ? "ascending" : dir === "desc" ? "descending" : "none"}>
                  <button className="mem-sort" onClick={h.column.getToggleSortingHandler()}>
                    {flexRender(h.column.columnDef.header, h.getContext())}
                    {dir === "asc" ? " ▲" : dir === "desc" ? " ▼" : ""}
                  </button>
                </div>
              );
            })}
          </div>
          </div>
        ))}
        <div ref={scroller} data-testid="mem-scroll" className="mem-scroll" role="rowgroup" tabIndex={0} aria-label="Class rows">
          {head && total === 0 && <p className="muted p-3">No class matches this filter.</p>}
          <div style={{ height: v.getTotalSize(), position: "relative" }}>
            {items.map((vi) => {
              const r = rowAt(vi.index);
              const name = r && visibleText(r.class_name).text;
              return (
                <div role="row" aria-rowindex={vi.index + 2} key={vi.key} className="mem-row" style={{ transform: `translateY(${vi.start}px)` }}>
                  <div role="cell" className="mem-name" title={name}>
                    {r ? name || "(default package)" : "…"}
                  </div>
                  <div role="cell" className="mem-num">{r?.objects.toLocaleString("en-US")}</div>
                  <div role="cell" className="mem-num">{r && bytes(r.shallow_bytes)}</div>
                </div>
              );
            })}
          </div>
        </div>
      </div>
      )}
    </div>
  );
}
