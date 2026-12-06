import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { Sources } from "../../shell/Sources";

const v = (s: string) => visibleText(s).text;
const simple = (c: string) => c.slice(c.lastIndexOf(".") + 1);
const generated = (p: string) => /(^|\/)(target|build)\/generated/.test(p);

/**
 * Which classes of your code on the stacks your source folders hold, and why each missing one is missing, so a
 * class never just shows "not in your source folder" without a reason. More folders can be added here.
 */
export function SourceCoverage({ dump }: { dump: string }) {
  const q = useQuery({ queryKey: ["source-coverage", dump], queryFn: api.sourceCoverage });
  const [manage, setManage] = useState(false);
  const rows = q.data ?? [];
  if (rows.length === 0) return null;
  const missing = rows.filter((r) => !r.path);
  const gen = rows.filter((r) => r.path && generated(r.path)).length;
  const n = rows.length;
  return (
    <section className="flex flex-col gap-1 p-2 border-b min-w-0 [overflow-wrap:anywhere]" style={{ borderColor: "var(--hairline)" }} aria-label="Your code in your source folders">
      <p className="font-semibold">
        Your code on the stacks: {n} class{n === 1 ? "" : "es"}, {missing.length === 0 ? "all" : n - missing.length} found
      </p>
      {gen > 0 && <p className="muted text-xs">{gen} generated at build time (found under target/ or build/).</p>}
      {missing.length > 0 && (
        <ul className="flex flex-col gap-1" aria-label="Not found in your source folders">
          {missing.map((r) => (
            <li key={r.class} className="flex flex-col [overflow-wrap:anywhere]">
              <span className="mono" title={v(r.class)}>{v(simple(r.class))}</span>
              <span className="muted text-xs">{v(r.reason ?? "")}</span>
            </li>
          ))}
        </ul>
      )}
      <button className="btn btn-ghost self-start text-left" style={{ whiteSpace: "normal", height: "auto", padding: "4px 8px" }} aria-expanded={manage} onClick={() => setManage(!manage)}>Add another source folder</button>
      {manage && <Sources />}
    </section>
  );
}
