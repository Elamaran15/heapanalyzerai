import { describe, expect, it } from "vitest";
import type { Finding, PathHop, Severity } from "../../ipc/types";
import { explainHop, filterFindings, mergePaths, routeText, SEVERITIES, sortFindings, unfinished } from "./model";

const finding = (id: string, severity: Severity, retained_bytes: number, title_plain: string, detector = "d"): Finding => ({
  id, severity, retained_bytes, title_plain, detector, title_expert: `${title_plain} (expert)`, evidence: [],
  fix: { summary: "", steps: [], before: "", after: "" }, confidence: "medium", confidence_why: "",
});
const list = [finding("a", "low", 900, "Zebra"), finding("b", "critical", 10, "Apple"), finding("c", "critical", 50, "Mango", "static-collection"), finding("d", "high", 5, "Banana")];

describe("findings list", () => {
  it("sorts by severity (size breaks ties), by size and by title", () => {
    expect(sortFindings(list, "severity").map((f) => f.id)).toEqual(["c", "b", "d", "a"]);
    expect(sortFindings(list, "size").map((f) => f.id)).toEqual(["a", "c", "b", "d"]);
    expect(sortFindings(list, "title").map((f) => f.id)).toEqual(["b", "d", "c", "a"]);
  });
  it("filters by severity and by text in titles and detector", () => {
    expect(filterFindings(list, new Set<Severity>(["critical"]), "").map((f) => f.id)).toEqual(["b", "c"]);
    expect(filterFindings(list, new Set(SEVERITIES), "STATIC").map((f) => f.id)).toEqual(["c"]);
    expect(filterFindings(list, new Set(SEVERITIES), "banana (expert)").map((f) => f.id)).toEqual(["d"]);
    expect(filterFindings(list, new Set<Severity>(["low"]), "apple")).toEqual([]);
  });
  it("reports detector runs that did not finish", () => {
    expect(unfinished([{ detector: "a", status: "ok", ms: 1, message: null }])).toBeNull();
    expect(unfinished([
      { detector: "a", status: "failed", ms: 1, message: "x" },
      { detector: "b", status: "timed_out", ms: 1, message: null },
    ])).toBe("2 detectors did not finish: a (failed), b (timed out).");
  });
});

const hop = (object: number, class_name: string, field: string | null, root_kind: string | null = null): PathHop => ({ object, class_name, field, root_kind });
const paths = [
  [hop(1, "java.lang.Thread", null, "thread"), hop(2, "java.util.HashMap", "map"), hop(3, "java.util.HashMap$Node[]", "table")],
  [hop(4, "com.x.Cache", null, "system class"), hop(2, "java.util.HashMap", "MAP"), hop(3, "java.util.HashMap$Node[]", "table")],
  [hop(1, "java.lang.Thread", null, "thread"), hop(2, "java.util.HashMap", "map"), hop(3, "java.util.HashMap$Node[]", "table")],
];

describe("retention graph", () => {
  it("shows the first path and counts the rest", () => {
    const g = mergePaths(paths, false);
    expect(g.nodes.map((n) => n.id)).toEqual([1, 2, 3]);
    expect(g.edges).toEqual([{ from: 1, to: 2, field: "map" }, { from: 2, to: 3, field: "table" }]);
    expect(g.more).toBe(2);
  });
  it("merges every path by object id without duplicate nodes or edges", () => {
    const g = mergePaths(paths, true);
    expect(g.nodes.map((n) => n.id)).toEqual([1, 2, 3, 4]);
    expect(g.edges.map((e) => `${e.from}>${e.to}:${e.field}`)).toEqual(["1>2:map", "2>3:table", "4>2:MAP"]);
    expect(g.more).toBe(0);
    expect(g.nodes.find((n) => n.id === 3)?.target).toBe(true);
    expect(g.nodes.find((n) => n.id === 4)?.root_kind).toBe("system class");
  });
  it("explains a hop from structure only", () => {
    const g = mergePaths(paths, false);
    const [thread, map, arr] = g.nodes;
    expect(explainHop(arr, [{ from: map, field: "table" }], 12 * 1024 * 1024)).toBe(
      "HashMap.table holds HashMap$Node[] (12.0 MB retained). Removing this reference would free it unless another path also holds it.",
    );
    expect(explainHop(map, [{ from: thread, field: "map" }, { from: { ...thread, class_name: "com.x.Cache" }, field: "[3]" }], null)).toBe(
      "Thread.map and Cache[3] hold HashMap. Removing these references would free it unless another path also holds it.",
    );
    expect(explainHop(thread, [], null)).toMatch(/^Thread is a GC root \(thread\)\./);
  });
  it("makes hidden characters in names visible", () => {
    const [n] = mergePaths([[hop(1, "a.B‮evil", null, "x")]], false).nodes;
    expect(explainHop(n, [], null)).toContain("B\\u202Eevil");
  });
});

it("routeText shows each field on its holder and counts first", () => {
  const t = routeText({
    kind: "route", matched: 3, sampled: 50,
    hops: [
      { class_name: "a.Registry", field: null, root_kind: "system class" },
      { class_name: "java.lang.Object[]", field: "static byUser", root_kind: null },
      { class_name: "a.Session", field: "[7]", root_kind: null },
    ],
  });
  expect(t).toBe("a.Registry.byUser → java.lang.Object[] → a.Session (3 of 50 sampled objects)");
});
