import type { SourceTreeNode } from "../../ipc/types";

/** module: a folder holding a Java source root; root: `src/main/java` shown only beside another root; package: a folder under a root. */
export type TreeKind = "module" | "root" | "package" | "folder" | "file";
export interface TreeRow { path: string; label: string; title: string; depth: number; dir: boolean; kind: TreeKind; bytes: number | null }

interface Dir { dirs: Map<string, Dir>; files: SourceTreeNode[] }

const ROOT = /^src\/(main|test)\/java$/;

/**
 * The flat node list as an IDE-style project tree: folders first, then files, each under its folder. The Maven/Gradle
 * source root (`src/main/java`) is one segment, hidden unless a module has both main and test; folders under it are
 * packages (`com.acme.repo`). A chain of single folders or packages is one row. Rows under a path in `closed` are left out.
 */
export function treeRows(nodes: SourceTreeNode[], closed: Set<string>): TreeRow[] {
  const root: Dir = { dirs: new Map(), files: [] };
  for (const n of nodes) {
    if (n.dir) continue; // folders are implied by their files
    const parts = n.path.split("/").slice(0, -1);
    // The three source-root folders become one segment; joined back with "/" it is still the real path.
    for (let i = 0; i + 2 < parts.length; i++) if (ROOT.test(parts.slice(i, i + 3).join("/"))) parts.splice(i, 3, parts.slice(i, i + 3).join("/"));
    let d = root;
    for (const p of parts) {
      if (!d.dirs.has(p)) d.dirs.set(p, { dirs: new Map(), files: [] });
      d = d.dirs.get(p)!;
    }
    d.files.push(n);
  }
  const out: TreeRow[] = [];
  const sorted = (d: Dir) => [...d.dirs].sort(([a], [b]) => a.localeCompare(b));
  // pkg: the dotted package of `d` when it sits under a source root ("" right at the root), else null.
  const walk = (d: Dir, prefix: string, depth: number, pkg: string | null) => {
    const roots = sorted(d).filter(([n]) => ROOT.test(n)).length;
    for (const [name, sub] of sorted(d)) {
      if (ROOT.test(name)) {
        const hidden = roots === 1;
        if (!hidden) out.push({ path: prefix + name, label: name.split("/")[1], title: prefix + name, depth, dir: true, kind: "root", bytes: null });
        if (hidden || !closed.has(prefix + name)) walk(sub, `${prefix}${name}/`, hidden ? depth : depth + 1, "");
        continue;
      }
      const sep = pkg == null ? "/" : ".";
      let label = name;
      let path = prefix + name;
      let s = sub;
      while (s.files.length === 0 && s.dirs.size === 1 && !ROOT.test([...s.dirs.keys()][0])) {
        const [n2, s2] = [...s.dirs][0];
        label += sep + n2;
        path += `/${n2}`;
        s = s2;
      }
      const full = pkg ? `${pkg}.${label}` : label;
      const kind: TreeKind = pkg != null ? "package" : [...s.dirs.keys()].some((k) => ROOT.test(k)) ? "module" : "folder";
      out.push({ path, label, title: pkg != null ? full : path, depth, dir: true, kind, bytes: null });
      if (!closed.has(path)) walk(s, `${path}/`, depth + 1, pkg != null ? full : null);
    }
    for (const f of [...d.files].sort((a, b) => a.path.localeCompare(b.path))) {
      out.push({ path: f.path, label: f.path.slice(f.path.lastIndexOf("/") + 1), title: f.path, depth, dir: false, kind: "file", bytes: f.bytes_held });
    }
  };
  walk(root, "", 0, null);
  return out;
}
