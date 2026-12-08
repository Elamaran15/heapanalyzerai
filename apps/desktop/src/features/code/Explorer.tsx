import { useMemo, useState, type CSSProperties } from "react";
import { Box, ChevronDown, ChevronRight, FileCode, Folder, Package } from "lucide-react";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { isUnavailable, useSourceFiles } from "../../ipc/queries";
import { useSelection } from "../../state/selection";
import { YourCode } from "./YourCode";
import { SourceCoverage } from "./SourceCoverage";
import { treeRows, type TreeKind } from "./treeRows";

const ICON = { module: Box, root: Folder, folder: Folder, package: Package, file: FileCode } satisfies Record<TreeKind, unknown>;

// shortcut: Maven/Gradle layout only; upgrade when the engine reports class names.
const classOf = (path: string) => path.replace(/^.*?src\/(main|test)\/java\//, "").replace(/\.java$/, "").replaceAll("/", ".");

export function Explorer({ dump }: { dump: string }) {
  const [hotOnly, setHotOnly] = useState(true);
  const { data, error } = useSourceFiles(dump, hotOnly);
  const nodes = data ?? [];
  // Folders the user flipped: closed ones while only files holding memory show (all open by default),
  // opened ones while every file shows (only the top level open by default).
  const [flipped, setFlipped] = useState<{ hot: boolean; paths: Set<string> }>({ hot: hotOnly, paths: new Set() });
  const paths = flipped.hot === hotOnly ? flipped.paths : new Set<string>();
  const all = useMemo(() => treeRows(nodes, new Set()), [nodes]);
  const closed = hotOnly ? paths : new Set(all.filter((r) => r.dir && r.depth > 0 && !paths.has(r.path)).map((r) => r.path));
  const rows = treeRows(nodes, closed);
  const toggle = (p: string) =>
    setFlipped(() => {
      const n = new Set(paths);
      if (!n.delete(p)) n.add(p);
      return { hot: hotOnly, paths: n };
    });
  const select = useSelection((s) => s.select);
  const file = useSelection((s) => s.file);
  if (error && isUnavailable(error)) return <div className="text-sm muted p-2">Heap badges need a newer engine.</div>;
  return (
    <div className="text-sm">
      <YourCode dump={dump} />
      <SourceCoverage dump={dump} />
      <label className="flex items-center gap-2 p-2">
        <input type="checkbox" checked={hotOnly} onChange={(e) => setHotOnly(e.target.checked)} className="shrink-0" />
        <span className="min-w-0 [overflow-wrap:anywhere]">Only files holding memory</span>
      </label>
      {error && <div className="muted p-2">Could not list the source files.</div>}
      <ul aria-label="Source files" className="ft">
        {rows.map((r) => {
          const name = visibleText(r.label).text;
          const Icon = ICON[r.kind];
          // Indent guides: one hairline per level, under the chevron column of each parent.
          const lead = { paddingLeft: 8 + r.depth * 14, "--ft-depth": r.depth } as CSSProperties;
          const open = !closed.has(r.path);
          return (
            <li key={r.path}>
              {r.dir ? (
                <button className={`ft-row ft-${r.kind}`} style={lead} aria-expanded={open} title={visibleText(r.title).text} onClick={() => toggle(r.path)}>
                  {open ? <ChevronDown size={14} className="ft-chev" aria-hidden="true" /> : <ChevronRight size={14} className="ft-chev" aria-hidden="true" />}
                  <Icon size={14} className="ft-icon" aria-hidden="true" />
                  <span className="ft-name">{name}</span>
                </button>
              ) : (
                <button
                  className="ft-row ft-file"
                  style={lead}
                  aria-current={file === classOf(r.path) ? "true" : undefined}
                  title={visibleText(r.title).text}
                  onClick={() => select({ file: classOf(r.path), path: r.path })}
                >
                  <span className="ft-chev" aria-hidden="true" />
                  <Icon size={14} className="ft-icon" aria-hidden="true" />
                  <span className="ft-name">{name}</span>
                  {r.bytes != null && <span className="ft-size">{bytes(r.bytes)}</span>}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
