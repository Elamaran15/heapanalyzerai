import { describe, expect, it } from "vitest";
import { overview, stackOf, threads as mockThreads } from "../../../dev/mockIpc";
import type { FrameView, Origin, ThreadStack } from "../../../ipc/types";
import { layout, prefixTree, MAX_NODES } from "./layout";

const stacks = new Map(mockThreads.map((t) => [t.serial, stackOf(t.serial)]));

describe("prefixTree", () => {
  const nodes = prefixTree(overview, stacks);
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const path = (id: string): string[] => [...(byId.get(id)!.parent ? path(byId.get(id)!.parent!) : []), byId.get(id)!.label];

  // The mock's folds name the worker's pool frames "Thread pool"; its idle pool threads are one "Thread parking" fold
  // and so do not join that node. The http-nio threads end in the same plumbing fold.
  it("merges download-worker-3 with the other pool threads at the plumbing fold node", () => {
    const pool = nodes.filter((n) => n.label === "Thread pool" && !n.parent);
    expect(pool).toHaveLength(1);
    expect(pool[0].serials).toContain(31);
    expect(pool[0].threads).toBeGreaterThan(1);
  });

  it("counts one thread on the edge to ExportJob.run", () => {
    const run = nodes.find((n) => n.label === "ExportJob.run")!;
    expect(run.threads).toBe(1);
    expect(path(run.id)[0]).toBe("Thread pool");
  });

  it("opens readFully at ArchiveDownloader.java:88", () => {
    const n = nodes.find((x) => x.label === "ArchiveDownloader.readFully")!;
    expect(n.open?.frame.line).toBe(88);
  });

  it("past 300 nodes keeps the crash path and hangs counted more nodes under their parents", () => {
    const fv = (method: string, origin: Origin): FrameView => ({ class_name: "a.B", method, source_file: null, line: 1, native: false, locals: [], origin, locals_detail: [], retained_bytes: null });
    // 150 threads, each two frames deep under one shared entry frame; thread 9000 is the crash thread with the lightest path.
    const ov = Array.from({ length: 151 }, (_, i) => ({ ...overview[0], serial: 5000 + i, stack_hash: `h${i}`, is_crash: i === 150 }));
    const st = new Map(ov.map((o, i) => [o.serial, { frames: [fv(`leaf${i}`, "app"), fv(`mid${i}`, "app"), fv("entry", "app")], folds: [] }]));
    const big = prefixTree(ov.concat(ov.slice(0, 100).map((o, i) => ({ ...o, serial: 6000 + i, is_crash: false }))), new Map([...st, ...ov.slice(0, 100).map((o, i): [number, ThreadStack] => [6000 + i, st.get(o.serial)!])]));
    expect(big.length).toBeLessThanOrEqual(MAX_NODES);
    const crash = big.find((n) => n.label === "B.leaf150")!;
    expect(crash).toBeDefined();
    const ids = new Set(big.map((n) => n.id));
    expect(big.every((n) => !n.parent || ids.has(n.parent))).toBe(true);
    const more = big.filter((n) => n.more);
    expect(more.length).toBeGreaterThan(0);
    expect(more.every((n) => n.parent && n.threads > 0 && /^\d+ more paths$/.test(n.label))).toBe(true);
  });
});

describe("layout", () => {
  it("places children to the right of their parent", () => {
    const nodes = prefixTree(overview, stacks);
    const pos = new Map(layout(nodes).map((p) => [p.id, p]));
    for (const n of nodes) if (n.parent) expect(pos.get(n.id)!.x).toBeGreaterThan(pos.get(n.parent)!.x);
  });
});
