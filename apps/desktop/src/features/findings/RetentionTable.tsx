import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import type { PathHop } from "../../ipc/types";

/** The retention paths as text: one table per path, GC root first. */
export function RetentionTable({ paths, sizes }: { paths: PathHop[][]; sizes: Map<number, number | null> }) {
  return (
    <div className="ret-tables">
      {paths.map((p, i) => (
        <table key={i} className="fd-table">
          <caption>Path {i + 1} of {paths.length}, from the GC root to the object</caption>
          <thead>
            <tr><th scope="col">#</th><th scope="col">Class</th><th scope="col">Field</th><th scope="col" className="fd-num">Retained</th></tr>
          </thead>
          <tbody>
            {p.map((h, j) => {
              const size = sizes.get(h.object);
              return (
                <tr key={j}>
                  <td>{j + 1}</td>
                  <td className="mono">{visibleText(h.class_name).text}{h.root_kind ? ` (GC root: ${visibleText(h.root_kind).text})` : ""}</td>
                  <td className="mono">{h.field ? visibleText(h.field).text : "—"}</td>
                  <td className="fd-num">{size != null ? bytes(size) : "unknown"}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      ))}
    </div>
  );
}
