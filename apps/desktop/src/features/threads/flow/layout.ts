import dagre from "@dagrejs/dagre";
import { visibleText } from "../../../ipc/escape";
import type { ThreadOverview, ThreadStack, FrameView } from "../../../ipc/types";

/** One step of a call path shared by `threads` threads; the edge from its parent carries the same count. */
export interface FlowNode {
  id: string;
  parent: string | null;
  label: string;
  threads: number;
  /** Serials of the threads on this path (not set for a "more paths" node). */
  serials: number[];
  /** A stand-in for branches that are not drawn. */
  more?: true;
  /** A frame to open in the Code view; null for the start-up node and the "more paths" node. */
  open: { serial: number; index: number; frame: FrameView } | null;
}

export const MAX_NODES = 300;
export const NODE_H = 28;
export const nodeW = (label: string) => Math.min(label.length, 40) * 7 + 24;

const simple = (c: string) => c.slice(c.lastIndexOf(".") + 1);

/**
 * Entry point first. Threads with the same stack_hash share one fetched stack; every thread still counts.
 * A fold is one node named by its label, so pool plumbing merges across threads. Over MAX_NODES the heaviest
 * paths stay, the crash thread's path always stays, and hidden branches become "N more paths" under their parent.
 */
export function prefixTree(overview: ThreadOverview[], stacks: Map<number, ThreadStack>): FlowNode[] {
  const byHash = new Map<string, { serial: number; stack: ThreadStack }>();
  for (const t of overview) {
    const stack = stacks.get(t.serial);
    if (stack?.frames.length && !byHash.has(t.stack_hash)) byHash.set(t.stack_hash, { serial: t.serial, stack });
  }
  type N = FlowNode & { depth: number };
  const nodes: N[] = [];
  const child = new Map<string, N>();
  const crash = new Set<string>();
  for (const t of overview) {
    const rep = byHash.get(t.stack_hash);
    if (!rep) continue;
    const { frames, folds } = rep.stack;
    const foldAt = new Map(folds.map((f) => [f.start, f]));
    const steps: { label: string; open: FlowNode["open"] }[] = [];
    for (let i = 0; i < frames.length; ) {
      const fold = foldAt.get(i);
      if (fold) {
        steps.push({ label: visibleText(fold.label).text, open: null });
        i = fold.end + 1;
      } else {
        steps.push({ label: visibleText(`${simple(frames[i].class_name)}.${frames[i].method}`).text, open: { serial: rep.serial, index: i, frame: frames[i] } });
        i++;
      }
    }
    steps.reverse(); // oldest first
    let parent = null as N | null;
    for (const s of steps) {
      const key = `${parent?.id ?? ""}>${s.label}`;
      let n = child.get(key);
      if (!n) {
        n = { id: `n${nodes.length}`, parent: parent?.id ?? null, label: s.label, threads: 0, serials: [], open: s.open, depth: parent ? parent.depth + 1 : 0 };
        child.set(key, n);
        nodes.push(n);
      }
      n.threads++;
      n.serials.push(t.serial);
      if (t.is_crash) crash.add(n.id);
      parent = n;
    }
  }
  if (nodes.length <= MAX_NODES) return nodes;

  const order = [...nodes].sort((a, b) => b.threads - a.threads || a.depth - b.depth); // a parent always sorts before its children
  const pick = (budget: number) => {
    const kept = new Set<string>(nodes.filter((n) => crash.has(n.id)).map((n) => n.id));
    for (const n of order) if (kept.size < budget && (!n.parent || kept.has(n.parent))) kept.add(n.id);
    // Hidden branches, grouped under the kept node (or the root) they hang from.
    const top = new Map<string, string>();
    const more = new Map<string, { parent: string | null; threads: number; paths: number }>();
    const hasKid = new Set(nodes.map((n) => n.parent));
    const byId = new Map(nodes.map((n) => [n.id, n]));
    for (const n of nodes) {
      if (kept.has(n.id)) continue;
      const t = n.parent && !kept.has(n.parent) ? top.get(n.parent)! : n.id;
      top.set(n.id, t);
      const g = more.get(t) ?? { parent: byId.get(t)!.parent, threads: byId.get(t)!.threads, paths: 0 };
      if (!hasKid.has(n.id)) g.paths++;
      more.set(t, g);
    }
    const byParent = new Map<string | null, { threads: number; paths: number }>();
    for (const g of more.values()) {
      const e = byParent.get(g.parent) ?? { threads: 0, paths: 0 };
      byParent.set(g.parent, { threads: e.threads + g.threads, paths: e.paths + g.paths });
    }
    return { kept, byParent };
  };
  let budget = MAX_NODES;
  let r = pick(budget);
  while (r.kept.size + r.byParent.size > MAX_NODES && budget > 0) {
    budget -= r.kept.size + r.byParent.size - MAX_NODES;
    r = pick(budget);
  }
  const out: FlowNode[] = nodes.filter((n) => r.kept.has(n.id));
  for (const [parent, g] of r.byParent) {
    out.push({ id: `more:${parent ?? ""}`, parent, label: `${g.paths} more paths`, threads: g.threads, serials: [], open: null, more: true });
  }
  return out;
}

export function layout(nodes: FlowNode[]): { id: string; x: number; y: number }[] {
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir: "LR", nodesep: 24, ranksep: 40 });
  g.setDefaultEdgeLabel(() => ({}));
  for (const n of nodes) g.setNode(n.id, { width: nodeW(n.label), height: NODE_H });
  for (const n of nodes) if (n.parent) g.setEdge(n.parent, n.id);
  dagre.layout(g);
  return nodes.map((n) => {
    const { x, y } = g.node(n.id);
    return { id: n.id, x, y };
  });
}
