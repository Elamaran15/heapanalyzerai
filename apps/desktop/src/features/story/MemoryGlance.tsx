import { Term } from "../../ui/Term";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import type { Report } from "../../ipc/types";

export function MemoryGlance({ report, note }: { report: Report; note?: string }) {
  const total = report.summary.shallow_bytes || 1;
  const top = report.top_classes.slice(0, 4);
  const rest = total - top.reduce((a, r) => a + r.shallow_bytes, 0);
  const rows = [...top.map((r) => ({ name: r.class_name, n: r.shallow_bytes })), ...(rest > 0 ? [{ name: "Everything else", n: rest }] : [])];
  return (
    <section className="sec">
      <h2>Memory at a glance</h2>
      {rows.map((r, i) => {
        const pct = Math.round((100 * r.n) / total);
        return (
          <div key={r.name} className="memrow">
            <code className="what">{visibleText(r.name).text}</code>
            <span className="num">{bytes(r.n)}</span>
            <span className="bar" role="img" aria-label={`${pct}% of memory`}>
              <i style={{ width: `${pct}%` }} />
            </span>
            {i === 0 && note && <span className="note">{note}</span>}
          </div>
        );
      })}
      <p className="faint">
        <Term id="shallow-size">Shallow sizes</Term>: the memory each class's objects take themselves. What they keep alive (their{" "}
        <Term id="retained-size">retained size</Term>) is in Memory, Dominator tree.
      </p>
    </section>
  );
}
