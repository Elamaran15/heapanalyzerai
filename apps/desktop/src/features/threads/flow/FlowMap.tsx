import { useMemo, useRef, useState, type KeyboardEvent } from "react";
import { visibleText } from "../../../ipc/escape";
import type { Frame } from "../../../ipc/types";
import { layout, NODE_H, nodeW, type FlowNode } from "./layout";

const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
const PAD = 12;

export function FlowMap({ nodes, onOpenFrame }: { nodes: FlowNode[]; onOpenFrame(f: Frame, thread: number, index: number): void }) {
  const pos = useMemo(() => new Map(layout(nodes).map((p) => [p.id, p])), [nodes]);
  const byId = useMemo(() => new Map(nodes.map((n) => [n.id, n])), [nodes]);
  const [cur, setCur] = useState(nodes[0]?.id);
  const root = useRef<SVGSVGElement>(null);
  const tab = byId.has(cur ?? "") ? cur : nodes[0]?.id;
  const maxX = Math.max(0, ...nodes.map((n) => pos.get(n.id)!.x + nodeW(n.label) / 2));
  const maxY = Math.max(0, ...nodes.map((n) => pos.get(n.id)!.y + NODE_H / 2));

  const go = (id: string | undefined) => {
    if (!id) return;
    setCur(id);
    root.current?.querySelector<SVGElement>(`[data-id="${id}"]`)?.focus();
  };
  function onKeyDown(e: KeyboardEvent, n: FlowNode) {
    const p = pos.get(n.id)!;
    const near = (dir: 1 | -1) =>
      nodes.filter((o) => o !== n && pos.get(o.id)!.x === p.x && (pos.get(o.id)!.y - p.y) * dir > 0).sort((a, b) => Math.abs(pos.get(a.id)!.y - p.y) - Math.abs(pos.get(b.id)!.y - p.y))[0];
    const kids = nodes.filter((o) => o.parent === n.id).sort((a, b) => pos.get(a.id)!.y - pos.get(b.id)!.y);
    const next = { ArrowRight: kids[0], ArrowLeft: n.parent ? byId.get(n.parent) : undefined, ArrowDown: near(1), ArrowUp: near(-1) }[e.key];
    if (e.key === "Enter" && n.open) onOpenFrame(n.open.frame, n.open.serial, n.open.index);
    else if (e.key in { ArrowRight: 1, ArrowLeft: 1, ArrowDown: 1, ArrowUp: 1 }) go(next?.id);
    else return;
    e.preventDefault();
  }

  return (
    <div className="th-flow">
      <svg ref={root} role="group" aria-label="Call paths shared by threads, entry point on the left" width={maxX + 2 * PAD} height={maxY + 2 * PAD}>
        <g transform={`translate(${PAD},${PAD})`}>
          {nodes.map((n) => {
            if (!n.parent) return null;
            const a = pos.get(n.parent)!, b = pos.get(n.id)!;
            const x1 = a.x + nodeW(byId.get(n.parent)!.label) / 2, x2 = b.x - nodeW(n.label) / 2, mid = (x1 + x2) / 2;
            return <path key={n.id} className="th-flow-edge" d={`M${x1},${a.y} C${mid},${a.y} ${mid},${b.y} ${x2},${b.y}`} strokeWidth={Math.min(1 + n.threads, 8)} fill="none" />;
          })}
          {nodes.map((n) => {
            const p = pos.get(n.id)!, w = nodeW(n.label);
            const label = visibleText(n.label).text;
            const text = label.length > 40 ? label.slice(0, 39) + "…" : label;
            return (
              <g
                key={n.id}
                data-id={n.id}
                role="button"
                tabIndex={n.id === tab ? 0 : -1}
                aria-label={n.threads ? `${label}, ${plural(n.threads, "thread")}${n.open ? ", Enter opens it in the Code view" : ""}` : label}
                className="th-flow-node"
                transform={`translate(${p.x - w / 2},${p.y - NODE_H / 2})`}
                onFocus={() => setCur(n.id)}
                onClick={() => n.open && onOpenFrame(n.open.frame, n.open.serial, n.open.index)}
                onKeyDown={(e) => onKeyDown(e, n)}
              >
                <title>{n.threads ? plural(n.threads, "thread") : label}</title>
                <rect width={w} height={NODE_H} rx={4} />
                <text x={12} y={NODE_H / 2} dominantBaseline="central">{text}</text>
              </g>
            );
          })}
        </g>
      </svg>
    </div>
  );
}
