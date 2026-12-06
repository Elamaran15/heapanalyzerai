import { describe, expect, it } from "vitest";
import type { DominatorPage, DominatorRow } from "../../ipc/types";
import { flatten, treeKey } from "./DominatorTree";

const row = (id: number, child_count = 0): DominatorRow => ({ id, class_name: `C${id}`, kind: "instance", shallow_bytes: 16, retained_bytes: 100, child_count });
// Roots 1 and 2; 1 has 3 children served two per page.
const pages: Record<string, DominatorPage> = {
  "null:0": { rows: [row(1, 3), row(2)], total: 2 },
  "1:0": { rows: [row(10), row(11)], total: 3 },
  "1:1": { rows: [row(12)], total: 3 },
};
const page = (p: number | null, i: number) => pages[`${p}:${i}`];
const shape = (rows: ReturnType<typeof flatten>) => rows.map((r) => (r.kind === "node" ? `${r.level}:${r.row.id}${r.expanded ? "-" : ""}` : `${r.level}:${r.kind}`));

describe("dominator treegrid", () => {
  it("flattens expanded parents depth first, with a Load more row and a loading row", () => {
    expect(shape(flatten(new Map([[null, 1]]), page))).toEqual(["1:1", "1:2"]);
    const open = new Map<number | null, number>([[null, 1], [1, 1]]);
    const rows = flatten(open, page);
    expect(shape(rows)).toEqual(["1:1-", "2:10", "2:11", "2:more", "1:2"]);
    expect(rows[3]).toMatchObject({ kind: "more", parent: 1, remaining: 1 });
    expect(shape(flatten(new Map<number | null, number>([[null, 1], [1, 2]]), page))).toEqual(["1:1-", "2:10", "2:11", "2:12", "1:2"]);
    expect(shape(flatten(new Map<number | null, number>([[null, 1], [2, 1]]), page))).toEqual(["1:1", "1:2-", "2:loading"]);
  });

  it("Right expands, then enters; Left collapses, then goes to the parent", () => {
    const closed = flatten(new Map([[null, 1]]), page);
    expect(treeKey(closed, 0, "ArrowRight")).toEqual({ expand: 1 });
    expect(treeKey(closed, 1, "ArrowRight")).toBeNull(); // a leaf
    const open = flatten(new Map<number | null, number>([[null, 1], [1, 1]]), page);
    expect(treeKey(open, 0, "ArrowRight")).toEqual({ focus: 1 });
    expect(treeKey(open, 0, "ArrowLeft")).toEqual({ collapse: 1 });
    expect(treeKey(open, 2, "ArrowLeft")).toEqual({ focus: 0 });
    expect(treeKey(open, 3, "ArrowLeft")).toEqual({ focus: 0 });
    expect(treeKey(open, 0, "ArrowLeft")).toEqual({ collapse: 1 });
    expect(treeKey(closed, 0, "ArrowLeft")).toBeNull(); // a root has no parent
  });

  it("Up and Down move and stop at the ends; Enter inspects a node or loads more", () => {
    const open = flatten(new Map<number | null, number>([[null, 1], [1, 1]]), page);
    expect(treeKey(open, 0, "ArrowUp")).toEqual({ focus: 0 });
    expect(treeKey(open, 4, "ArrowDown")).toEqual({ focus: 4 });
    expect(treeKey(open, 1, "ArrowDown")).toEqual({ focus: 2 });
    expect(treeKey(open, 1, "Enter")).toEqual({ inspect: 10 });
    expect(treeKey(open, 3, "Enter")).toEqual({ more: 1 });
    expect(treeKey(open, 1, "x")).toBeNull();
  });
});
