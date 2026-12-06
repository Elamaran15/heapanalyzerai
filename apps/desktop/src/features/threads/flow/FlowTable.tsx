import type { FlowNode } from "./layout";

/** Each path from the entry point to where threads stop, as text. */
export function FlowTable({ nodes }: { nodes: FlowNode[] }) {
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const hasChild = new Set(nodes.map((n) => n.parent));
  const path = (n: FlowNode): string => (n.parent ? `${path(byId.get(n.parent)!)} › ${n.label}` : n.label);
  return (
    <table className="th-flow-table">
      <caption className="sr-only">Call paths shared by threads</caption>
      <thead>
        <tr><th scope="col">Path from the thread entry point</th><th scope="col">Threads</th><th scope="col">Note</th></tr>
      </thead>
      <tbody>
        {nodes.filter((n) => !hasChild.has(n.id)).map((n) => (
          <tr key={n.id}><td>{path(n)}</td><td>{n.threads || ""}</td><td>{n.more ? "Cut: these paths are not listed" : ""}</td></tr>
        ))}
      </tbody>
    </table>
  );
}
