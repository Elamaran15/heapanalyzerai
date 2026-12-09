import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useDominatorPages } from "../../ipc/queries";
import type { DominatorPage, DominatorRow } from "../../ipc/types";
import { inspect } from "../inspector/ObjectInspector";
import { Waiting } from "../../ui/Waiting";

export const DOM_PAGE = 200;
type Parent = number | null;
export type TreeRow =
  | { kind: "node"; row: DominatorRow; parent: Parent; level: number; expanded: boolean; pos: number; size: number }
  | { kind: "more"; parent: Parent; level: number; remaining: number }
  | { kind: "loading"; parent: Parent; level: number };

/** Visible rows, depth first. `open` maps each expanded parent (null = the roots) to the pages it has asked for. */
export function flatten(open: Map<Parent, number>, page: (parent: Parent, i: number) => DominatorPage | undefined, parent: Parent = null, level = 1): TreeRow[] {
  const out: TreeRow[] = [];
  let rows: DominatorRow[] = [];
  let total = 0;
  let pending = false;
  for (let i = 0; i < (open.get(parent) ?? 0); i++) {
    const p = page(parent, i);
    if (!p) {
      pending = true;
      break;
    }
    rows = rows.concat(p.rows);
    total = p.total;
  }
  rows.forEach((row, i) => {
    const expanded = open.has(row.id);
    out.push({ kind: "node", row, parent, level, expanded, pos: i + 1, size: total });
    if (expanded) out.push(...flatten(open, page, row.id, level + 1));
  });
  if (pending) out.push({ kind: "loading", parent, level });
  else if (rows.length < total) out.push({ kind: "more", parent, level, remaining: total - rows.length });
  return out;
}

export type TreeAction = { focus: number } | { expand: number } | { collapse: number } | { more: Parent } | { inspect: number } | null;

/** The treegrid keyboard pattern: Up/Down move, Right expands or enters, Left collapses or goes to the parent, Enter acts. */
export function treeKey(rows: TreeRow[], i: number, key: string): TreeAction {
  const r = rows[i];
  if (!r) return null;
  const parentRow = () => {
    for (let j = i - 1; j >= 0; j--) if (rows[j].level < r.level) return { focus: j };
    return null;
  };
  switch (key) {
    case "ArrowDown":
      return { focus: Math.min(i + 1, rows.length - 1) };
    case "ArrowUp":
      return { focus: Math.max(i - 1, 0) };
    case "Home":
      return { focus: 0 };
    case "End":
      return { focus: rows.length - 1 };
    case "ArrowRight":
      if (r.kind !== "node" || r.row.child_count === 0) return null;
      return r.expanded ? { focus: i + 1 } : { expand: r.row.id };
    case "ArrowLeft":
      return r.kind === "node" && r.expanded ? { collapse: r.row.id } : parentRow();
    case "Enter":
      return r.kind === "node" ? { inspect: r.row.id } : r.kind === "more" ? { more: r.parent } : null;
  }
  return null;
}

const KIND: Record<DominatorRow["kind"], string> = { instance: "Object", object_array: "Object array", primitive_array: "Primitive array", class: "Class" };

export function DominatorTree({ dump, heapBytes }: { dump: string | null; heapBytes: number }) {
  const [open, setOpen] = useState<Map<Parent, number>>(() => new Map([[null, 1]]));
  const [cur, setCur] = useState(0);
  const wantFocus = useRef(false);
  const scroller = useRef<HTMLDivElement>(null);
  const keys = useMemo(() => [...open].flatMap(([parent, n]) => Array.from({ length: n }, (_, page) => ({ parent, page }))), [open]);
  const results = useDominatorPages(dump, keys, DOM_PAGE);
  const failed = results.find((r) => r.isError);
  const data = results.map((r) => r.data);
  const at = new Map(keys.map((k, i) => [`${k.parent}:${k.page}`, data[i]]));
  const rows = flatten(open, (p, i) => at.get(`${p}:${i}`));
  const focusIdx = Math.min(cur, Math.max(rows.length - 1, 0));

  const v = useVirtualizer({ count: rows.length, getScrollElement: () => scroller.current, estimateSize: () => 28, overscan: 10 });
  const items = v.getVirtualItems();
  useEffect(() => {
    if (!wantFocus.current) return;
    const el = scroller.current?.querySelector<HTMLElement>(`[data-idx="${focusIdx}"]`);
    if (el) {
      el.focus();
      wantFocus.current = false;
    }
  });

  const setPages = (parent: Parent, n: number | null) =>
    setOpen((o) => {
      const next = new Map(o);
      if (n == null) next.delete(parent);
      else next.set(parent, n);
      return next;
    });
  const run = (a: TreeAction) => {
    if (!a) return false;
    if ("focus" in a) {
      setCur(a.focus);
      v.scrollToIndex(a.focus);
      // A row already rendered takes focus now; one scrolled into view takes it after the next render.
      const el = scroller.current?.querySelector<HTMLElement>(`[data-idx="${a.focus}"]`);
      if (el) el.focus();
      else wantFocus.current = true;
    } else if ("expand" in a) setPages(a.expand, 1);
    else if ("collapse" in a) setPages(a.collapse, null);
    else if ("more" in a) setPages(a.more, (open.get(a.more) ?? 1) + 1);
    else inspect(a.inspect);
    return true;
  };
  const onKeyDown = (e: KeyboardEvent, i: number) => {
    if (run(treeKey(rows, i, e.key))) e.preventDefault();
  };

  if (failed) return <p className="p-4" role="alert">Could not read the dominator tree: {visibleText(String(failed.error)).text}</p>;
  return (
    <div role="treegrid" aria-label="Dominator tree" aria-rowcount={rows.length + 1} aria-colcount={5} className="mem-grid">
      <div role="row" aria-rowindex={1} className="mem-row mem-head dom-row">
        <div role="columnheader">Class</div>
        <div role="columnheader">Kind</div>
        <div role="columnheader" className="mem-num">Shallow</div>
        <div role="columnheader" className="mem-num">Retained</div>
        <div role="columnheader" className="mem-num">% of heap</div>
      </div>
      <div ref={scroller} className="mem-scroll" role="rowgroup">
        <div style={{ height: v.getTotalSize(), position: "relative" }}>
          {items.map((vi) => {
            const r = rows[vi.index];
            const common = {
              role: "row",
              "data-idx": vi.index,
              "aria-rowindex": vi.index + 2,
              "aria-level": r.level,
              tabIndex: vi.index === focusIdx ? 0 : -1,
              className: "mem-row dom-row",
              style: { transform: `translateY(${vi.start}px)` },
              onFocus: () => setCur(vi.index),
              onKeyDown: (e: KeyboardEvent) => onKeyDown(e, vi.index),
            } as const;
            const indent = { paddingLeft: (r.level - 1) * 16 };
            if (r.kind !== "node")
              return (
                <div key={vi.key} {...common} onClick={() => r.kind === "more" && run({ more: r.parent })}>
                  <div role="gridcell" aria-colspan={5} style={indent} className={r.kind === "more" ? "dom-more" : "muted"}>
                    {r.kind === "more" ? `Load more (${r.remaining.toLocaleString("en-US")} not shown)` : <Waiting />}
                  </div>
                </div>
              );
            const d = r.row;
            const name = visibleText(d.class_name).text;
            return (
              <div
                key={vi.key}
                {...common}
                aria-expanded={d.child_count > 0 ? r.expanded : undefined}
                aria-posinset={r.pos}
                aria-setsize={r.size}
                onClick={(e) => {
                  setCur(vi.index);
                  // The second click of a double-click opens the inspector; it must not collapse the row again.
                  if (d.child_count > 0 && e.detail < 2) setPages(d.id, r.expanded ? null : 1);
                }}
                onDoubleClick={() => inspect(d.id)}
              >
                <div role="gridcell" className="mem-name" style={indent} title={name}>
                  <span aria-hidden="true" className="dom-twisty">{d.child_count === 0 ? "" : r.expanded ? "▾" : "▸"}</span>
                  {name}
                </div>
                <div role="gridcell">{KIND[d.kind]}</div>
                <div role="gridcell" className="mem-num">{bytes(d.shallow_bytes)}</div>
                <div role="gridcell" className="mem-num">{bytes(d.retained_bytes)}</div>
                <div role="gridcell" className="mem-num">{heapBytes > 0 ? `${((100 * d.retained_bytes) / heapBytes).toFixed(1)}%` : ""}</div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
