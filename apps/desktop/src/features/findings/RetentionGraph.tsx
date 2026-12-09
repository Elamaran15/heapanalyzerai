import { useMemo, useRef, useState, type KeyboardEvent } from "react";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useRetainedSizes, useRetentionPaths } from "../../ipc/queries";
import { explainHop, layoutGraph, mergePaths, NODE_H, nodeWidth, simple, type REdge, type RNode } from "./model";
import { RetentionTable } from "./RetentionTable";
import { Waiting } from "../../ui/Waiting";

const PAD = 12;

/** Why an object stays alive: the merged GC-root paths as a graph or a table (FR-VIEW-04). */
export function Retention({ dump, objectId }: { dump: string; objectId: number }) {
  const q = useRetentionPaths(dump, objectId);
  const [all, setAll] = useState(false);
  const [table, setTable] = useState(false);
  const [sel, setSel] = useState<number | null>(null);
  const g = useMemo(() => (q.data ? mergePaths(q.data.paths, all) : null), [q.data, all]);
  const ids = useMemo(() => [...new Set(q.data?.paths.flat().map((h) => h.object))].slice(0, 500), [q.data]);
  const sz = useRetainedSizes(dump, ids);
  const sizes = useMemo(() => new Map((sz.data ?? []).map((s) => [s.id, s.retained_bytes])), [sz.data]);

  if (q.isError) return <p role="alert">Could not trace this object: {visibleText(String(q.error)).text}</p>;
  if (!q.data || !g) return <p className="muted" role="status"><Waiting text="Tracing paths to GC roots…" /></p>;
  const { paths, weak_only, truncated } = q.data;
  const byId = new Map(g.nodes.map((n) => [n.id, n]));
  const node = sel != null ? byId.get(sel) : undefined;
  const explain = node && explainHop(node, g.edges.filter((e) => e.to === node.id).map((e) => ({ from: byId.get(e.from)!, field: e.field })), sizes.get(node.id) ?? null);

  return (
    <section aria-label="Retention" className="ret">
      {weak_only && <p role="note">Only weak or soft references keep this alive. The garbage collector can free it when memory runs short.</p>}
      {truncated && <p role="note">The search stopped early, so these are not all the paths.</p>}
      {paths.length === 0 ? (
        <p>No path to a GC root. The object is unreachable and the next collection frees it.</p>
      ) : (
        <>
          <div className="fd-bar">
            <button className="fd-chip" aria-pressed={table} onClick={() => setTable(!table)}>{table ? "Show as graph" : "Show as table"}</button>
          </div>
          {table ? (
            <RetentionTable paths={paths} sizes={sizes} />
          ) : (
            <>
              <RetentionGraph nodes={g.nodes} edges={g.edges} sizes={sizes} selected={sel} onSelect={setSel} />
              {g.more > 0 && (
                <button className="fd-chip" onClick={() => setAll(true)}>
                  +{g.more} more path{g.more === 1 ? "" : "s"}
                </button>
              )}
              <div className="ret-explain" role="status" aria-live="polite">
                {explain ? (
                  <>
                    <strong>Explain this hop: </strong>
                    {explain}
                  </>
                ) : (
                  <span className="muted">Select a box (Enter, or click) to explain the hop that holds it.</span>
                )}
              </div>
            </>
          )}
        </>
      )}
    </section>
  );
}

function RetentionGraph({ nodes, edges, sizes, selected, onSelect }: { nodes: RNode[]; edges: REdge[]; sizes: Map<number, number | null>; selected: number | null; onSelect(id: number): void }) {
  const pos = useMemo(() => layoutGraph(nodes, edges), [nodes, edges]);
  const byId = useMemo(() => new Map(nodes.map((n) => [n.id, n])), [nodes]);
  const [cur, setCur] = useState<number | undefined>(nodes[0]?.id);
  const root = useRef<SVGSVGElement>(null);
  const tab = cur != null && byId.has(cur) ? cur : nodes[0]?.id;
  const maxX = Math.max(0, ...nodes.map((n) => pos.get(n.id)!.x + nodeWidth(n) / 2));
  const maxY = Math.max(0, ...nodes.map((n) => pos.get(n.id)!.y + NODE_H / 2));

  const go = (id: number | undefined) => {
    if (id == null) return;
    setCur(id);
    root.current?.querySelector<SVGElement>(`[data-id="${id}"]`)?.focus();
  };
  const byY = (a: number, b: number) => pos.get(a)!.y - pos.get(b)!.y;
  function onKeyDown(e: KeyboardEvent, n: RNode) {
    const p = pos.get(n.id)!;
    const column = nodes.filter((o) => pos.get(o.id)!.x === p.x).map((o) => o.id).sort(byY);
    const i = column.indexOf(n.id);
    const next = {
      ArrowRight: edges.filter((x) => x.from === n.id).map((x) => x.to).sort(byY)[0],
      ArrowLeft: edges.filter((x) => x.to === n.id).map((x) => x.from).sort(byY)[0],
      ArrowDown: column[i + 1],
      ArrowUp: column[i - 1],
    }[e.key];
    if (e.key === "Enter" || e.key === " ") onSelect(n.id);
    else if (e.key in { ArrowRight: 1, ArrowLeft: 1, ArrowDown: 1, ArrowUp: 1 }) go(next);
    else return;
    e.preventDefault();
  }

  return (
    <div className="ret-graph">
      <svg ref={root} role="group" aria-label="Paths from GC roots (left) to the object (right). Arrow keys move along references." width={maxX + 2 * PAD} height={maxY + 2 * PAD}>
        <g transform={`translate(${PAD},${PAD})`}>
          <g aria-hidden="true">
            {edges.map((e) => {
              const a = pos.get(e.from)!, b = pos.get(e.to)!;
              const x1 = a.x + nodeWidth(byId.get(e.from)!) / 2, x2 = b.x - nodeWidth(byId.get(e.to)!) / 2, mid = (x1 + x2) / 2;
              return (
                <g key={`${e.from}>${e.to}`}>
                  <path className="ret-edge" d={`M${x1},${a.y} C${mid},${a.y} ${mid},${b.y} ${x2},${b.y}`} fill="none" />
                  {e.field && (
                    <text className="ret-edge-label" x={mid} y={(a.y + b.y) / 2 - 4} textAnchor="middle">
                      {visibleText(e.field, 24).text}
                    </text>
                  )}
                </g>
              );
            })}
          </g>
          {nodes.map((n) => {
            const p = pos.get(n.id)!, w = nodeWidth(n);
            const name = visibleText(simple(n.class_name)).text;
            const size = sizes.get(n.id);
            const short = name.length > 36 ? name.slice(0, 35) + "…" : name;
            const line2 = `${n.root_kind ? "GC root · " : ""}${size != null ? bytes(size) : "size unknown"}`;
            // The <title> names the node; it starts with the visible text so speech-input users can say what they see.
            const label = `${short} ${line2}${n.root_kind ? ` (${visibleText(n.root_kind).text})` : ""}, ${visibleText(n.class_name).text}${size != null ? " retained" : ""}${n.target ? ", the traced object" : ""}`;
            return (
              <g
                key={n.id}
                data-id={n.id}
                role="button"
                tabIndex={n.id === tab ? 0 : -1}
                aria-pressed={selected === n.id}
                className={`ret-node${n.root_kind ? " ret-root" : ""}${n.target ? " ret-target" : ""}`}
                transform={`translate(${p.x - w / 2},${p.y - NODE_H / 2})`}
                onFocus={() => setCur(n.id)}
                onClick={() => onSelect(n.id)}
                onKeyDown={(e) => onKeyDown(e, n)}
              >
                <title>{label}</title>
                <rect width={w} height={NODE_H} rx={4} />
                <text x={10} y={15}>{short}</text>
                <text x={10} y={31} className="ret-size">{line2}</text>
              </g>
            );
          })}
        </g>
      </svg>
    </div>
  );
}
