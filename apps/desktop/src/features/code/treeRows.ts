import type { SourceTreeNode } from "../../ipc/types";

export interface TreeRow { path: string; label: string; depth: number; dir: boolean; bytes: number | null }

interface Dir { dirs: Map<string, Dir>; files: SourceTreeNode[] }

/**
 * The flat node list as an IDE-style tree: folders first, then files, each under its folder. A chain of
 * single folders (`src/main/java/com/acme`) is one row. Rows under a folder in `closed` are left out.
 */
export function treeRows(nodes: SourceTreeNode[], closed: Set<string>): TreeRow[] {
  const root: Dir = { dirs: new Map(), files: [] };
  for (const n of nodes) {
    if (n.dir) continue; // folders are implied by their files
    const parts = n.path.split("/");
    let d = root;
    for (const p of parts.slice(0, -1)) {
      if (!d.dirs.has(p)) d.dirs.set(p, { dirs: new Map(), files: [] });
      d = d.dirs.get(p)!;
    }
    d.files.push(n);
  }
  const out: TreeRow[] = [];
  const walk = (d: Dir, prefix: string, depth: number) => {
    for (const [name, sub] of [...d.dirs].sort(([a], [b]) => a.localeCompare(b))) {
      let label = name;
      let path = prefix + name;
      let s = sub;
      while (s.files.length === 0 && s.dirs.size === 1) {
        const [n2, s2] = [...s.dirs][0];
        label += `/${n2}`;
        path += `/${n2}`;
        s = s2;
      }
      out.push({ path, label, depth, dir: true, bytes: null });
      if (!closed.has(path)) walk(s, `${path}/`, depth + 1);
    }
    for (const f of [...d.files].sort((a, b) => a.path.localeCompare(b.path))) {
      out.push({ path: f.path, label: f.path.slice(f.path.lastIndexOf("/") + 1), depth, dir: false, bytes: f.bytes_held });
    }
  };
  walk(root, "", 0);
  return out;
}
