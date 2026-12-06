import dagre from "@dagrejs/dagre";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import type { Citation, FindingConfidence, DetectorRun, Finding, PathHop, Severity } from "../../ipc/types";

export const SEVERITIES: Severity[] = ["critical", "high", "medium", "low"];
export const SEVERITY_LABEL: Record<Severity, string> = { critical: "Critical", high: "High", medium: "Medium", low: "Low" };
// A shape per severity so it never relies on colour alone.
export const SEVERITY_GLYPH: Record<Severity, string> = { critical: "◆", high: "▲", medium: "■", low: "○" };

export const CONFIDENCE_LABEL: Record<FindingConfidence, string> = { high: "High", medium: "Medium", low: "Low" };

/** "3 of 50: Registry.byUser → Object[]": each field shown on the class that holds it. Heap text, escaped. */
export function routeText(c: Extract<Citation, { kind: "route" }>): string {
  const t = (s: string) => visibleText(s).text;
  const hops = c.hops.map((h, i) => {
    const next = c.hops[i + 1]?.field;
    // Array slots ("[7]") differ per object and say nothing; leave them out.
    const f = next?.startsWith("[") ? undefined : next?.replace(/^static /, "");
    return f ? `${t(h.class_name)}.${t(f)}` : t(h.class_name);
  });
  return `${hops.join(" → ")} (${c.matched} of ${c.sampled} sampled objects)`;
}

export type SortBy = "severity" | "size" | "title";
const rank = (s: Severity) => SEVERITIES.indexOf(s);
const CMP: Record<SortBy, (a: Finding, b: Finding) => number> = {
  severity: (a, b) => rank(a.severity) - rank(b.severity) || b.retained_bytes - a.retained_bytes,
  size: (a, b) => b.retained_bytes - a.retained_bytes,
  title: (a, b) => a.title_plain.localeCompare(b.title_plain),
};
export const sortFindings = (list: Finding[], by: SortBy) => [...list].sort(CMP[by]);

export function filterFindings(list: Finding[], severities: Set<Severity>, text: string) {
  const q = text.trim().toLowerCase();
  return list.filter((f) => severities.has(f.severity) && (!q || [f.title_plain, f.title_expert, f.detector].some((s) => s.toLowerCase().includes(q))));
}

const RUN_STATUS = { failed: "failed", timed_out: "timed out" } as const;
/** "2 detectors did not finish: a (failed), b (timed out)." or null when every run finished. */
export function unfinished(runs: DetectorRun[]): string | null {
  const bad = runs.filter((r) => r.status !== "ok");
  if (!bad.length) return null;
  const list = bad.map((r) => `${visibleText(r.detector).text} (${RUN_STATUS[r.status as keyof typeof RUN_STATUS]})`).join(", ");
  return `${bad.length} detector${bad.length === 1 ? "" : "s"} did not finish: ${list}.`;
}

export const simple = (c: string) => c.slice(c.lastIndexOf(".") + 1);

export interface RNode { id: number; class_name: string; root_kind: string | null; target: boolean }
export interface REdge { from: number; to: number; field: string | null }

/** Merges root-to-target paths into one graph by object id. Without `all`, only the first path is drawn and the rest are counted. */
export function mergePaths(paths: PathHop[][], all: boolean) {
  const shown = all ? paths : paths.slice(0, 1);
  const nodes = new Map<number, RNode>();
  const edges = new Map<string, REdge>();
  for (const p of shown)
    p.forEach((h, i) => {
      const n = nodes.get(h.object) ?? { id: h.object, class_name: h.class_name, root_kind: null, target: false };
      n.root_kind ??= h.root_kind;
      n.target ||= i === p.length - 1;
      nodes.set(h.object, n);
      const key = i > 0 ? `${p[i - 1].object}>${h.object}` : "";
      if (i > 0 && !edges.has(key)) edges.set(key, { from: p[i - 1].object, to: h.object, field: h.field });
    });
  return { nodes: [...nodes.values()], edges: [...edges.values()], more: paths.length - shown.length };
}

/** How `from` holds the next object: "HashMap.table", "Object[][2]". */
export function holder(fromClass: string, field: string | null) {
  const c = visibleText(simple(fromClass)).text;
  if (!field) return c;
  const f = visibleText(field).text;
  return f.startsWith("[") ? `${c}${f}` : `${c}.${f}`;
}

/** Plain-language text for the hop into `node`, built from structure only. */
export function explainHop(node: RNode, incoming: { from: RNode; field: string | null }[], retained: number | null): string {
  const name = visibleText(simple(node.class_name)).text;
  if (!incoming.length)
    return `${name} is a GC root (${visibleText(node.root_kind ?? "root").text}). The garbage collector never frees it, so everything it reaches stays alive.`;
  const size = retained != null ? ` (${bytes(retained)} retained)` : "";
  const who = incoming.map((e) => holder(e.from.class_name, e.field)).join(" and ");
  return `${who} hold${incoming.length === 1 ? "s" : ""} ${name}${size}. Removing ${incoming.length === 1 ? "this reference" : "these references"} would free it unless another path also holds it.`;
}

export const NODE_H = 40;
export const nodeWidth = (n: RNode) => Math.min(Math.max(simple(n.class_name).length, 12), 36) * 7 + 24;

export function layoutGraph(nodes: RNode[], edges: REdge[]) {
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir: "LR", nodesep: 24, ranksep: 90 });
  g.setDefaultEdgeLabel(() => ({}));
  for (const n of nodes) g.setNode(String(n.id), { width: nodeWidth(n), height: NODE_H });
  for (const e of edges) g.setEdge(String(e.from), String(e.to));
  dagre.layout(g);
  return new Map(nodes.map((n) => [n.id, { x: g.node(String(n.id)).x, y: g.node(String(n.id)).y }]));
}
