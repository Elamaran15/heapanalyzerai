// `?mock=worst`: worst-case data for break-testing the UI (dev only). Every name and value here is invented;
// only the shape is realistic: deep package names, generated lambda classes, a 60-frame main thread, objects
// with many fields and long text, counts in the tens of millions.
import type { EntryPage, Frame, LocalRef, ObjectSummary, FieldView, ThreadInfo } from "../ipc/api";

type Val = { prim: string } | { ref: number } | null;
interface Obj { cls: string; kind: ObjectSummary["kind"]; shallow: number; length?: number; text?: string; masked?: boolean; fields?: [string, string, Val][] }

const P = "com.example.logistics.platform.dispatch.routing";
const LAMBDA = "com.example.logistics.platform.jobs.util.BatchWindowScope$$Lambda$2048+0x0000000801a3c4d8";
const str = (text: string, masked = false): Obj => ({ cls: "java.lang.String", kind: "instance", shallow: 24, text, masked, fields: [["value", "byte[]", { ref: 0xaff0 }], ["coder", "byte", { prim: "0" }], ["hash", "int", { prim: "0" }]] });

export const graph: Record<number, Obj> = {
  0xa000: { cls: `${P}.job.ShipmentBatchPlanningJob`, kind: "instance", shallow: 24, fields: [["context", `${P}.job.DispatchContext`, { ref: 0xa010 }], ["batchId", "java.lang.String", { ref: 0xa101 }], ["retries", "int", { prim: "3" }], ["lastError", "java.lang.Throwable", null]] },
  0xa010: {
    cls: `${P}.job.DispatchContext`,
    kind: "instance",
    shallow: 40,
    fields: [
      ["pendingShipments", "java.util.List", { ref: 0xa020 }],
      ["sourceQueue", "java.lang.String", { ref: 0xa102 }],
      ["carrierClients", "java.util.Map", { ref: 0xa030 }],
      ["mode", `${P}.job.DispatchMode`, { ref: 0xa040 }],
      ["events", "java.util.List", { ref: 0xa050 }],
      ["batchId", "java.lang.String", { ref: 0xa101 }],
      ["warehouseId", "java.lang.Long", { ref: 0xa060 }],
      ["manualOverride", "boolean", { prim: "false" }],
      ["requestedBy", "java.lang.String", null],
      ["routeSegmentRepository", `${P}.repository.RouteSegmentRepository`, { ref: 0xa070 }],
      ["parcelAssignmentRepository", `${P}.repository.ParcelAssignmentRepository`, { ref: 0xa071 }],
      ["deliveryWindowDao", `${P}.dao.DeliveryWindowDao`, { ref: 0xa072 }],
      ["carrierApiPassword", "java.lang.String", { ref: 0xa103 }],
      ["batchSize", "int", { prim: "2500" }],
      ["maxDetourKm", "double", { prim: "7.25" }],
      ["startedAtEpochMillis", "long", { prim: "1700000000000" }],
      ["customerDisplayName", "java.lang.String", { ref: 0xa104 }],
      ["shipmentIdToShipment", "java.util.Map", { ref: 0xa030 }],
    ],
  },
  0xa020: { cls: "java.util.ArrayList", kind: "instance", shallow: 24, fields: [["elementData", "java.lang.Object[]", { ref: 0xa021 }], ["size", "int", { prim: "5" }], ["modCount", "int", { prim: "5" }]] },
  0xa021: { cls: "java.lang.Object[]", kind: "object_array", shallow: 56, length: 10 },
  0xa030: { cls: "java.util.HashMap", kind: "instance", shallow: 48, fields: [["table", "java.util.HashMap$Node[]", { ref: 0xa031 }], ["size", "int", { prim: "1284" }], ["threshold", "int", { prim: "1536" }]] },
  0xa031: { cls: "java.util.HashMap$Node[]", kind: "object_array", shallow: 8208, length: 2048 },
  0xa040: { cls: `${P}.job.DispatchMode`, kind: "instance", shallow: 24, fields: [["name", "java.lang.String", { ref: 0xa105 }], ["ordinal", "int", { prim: "2" }]] },
  0xa050: { cls: "java.util.ArrayList", kind: "instance", shallow: 24, fields: [["elementData", "java.lang.Object[]", { ref: 0xa051 }], ["size", "int", { prim: "1" }]] },
  0xa051: { cls: "java.lang.Object[]", kind: "object_array", shallow: 24, length: 1 },
  0xa060: { cls: "java.lang.Long", kind: "instance", shallow: 24, fields: [["value", "long", { prim: "4242" }]] },
  0xa070: { cls: `${P}.repository.RouteSegmentRepository`, kind: "instance", shallow: 16, fields: [] },
  0xa071: { cls: `${P}.repository.ParcelAssignmentRepository`, kind: "instance", shallow: 16, fields: [] },
  0xa072: { cls: `${P}.dao.DeliveryWindowDao`, kind: "instance", shallow: 16, fields: [] },
  0xa080: { cls: `${P}.planner.RoutePlanningHandler`, kind: "instance", shallow: 80, fields: [["context", `${P}.job.DispatchContext`, { ref: 0xa010 }], ["pending", "java.util.List", { ref: 0xa020 }], ["dryRun", "boolean", { prim: "false" }]] },
  0xa090: { cls: LAMBDA, kind: "instance", shallow: 24, fields: [["arg$1", `${P}.job.DispatchContext`, { ref: 0xa010 }]] },
  0xa101: str("batch-0000-1111-2222-333344445555"),
  0xa102: str("example-dispatch-events-test-region-1-partition-0003"),
  0xa103: str("not-a-real-password-just-test-data", true),
  0xa104: str("Aleksandra Wiśniewska-Kowalczyk — Example Freight Holdings (EMEA)"),
  0xa105: str("ROUTE_PLANNING"),
  0xaff0: { cls: "byte[]", kind: "primitive_array", shallow: 56, length: 33 },
};

// The shipment map's 1,284 entries are generated on demand: String keys and Shipment values.
const MAP_SIZE = 1284;
const KEY = 0xb0000, SHIPMENT = 0xc0000;
const shipmentKey = (i: number) => `SHP-2026-${String(i).padStart(6, "0")}`;
const generated = (id: number): Obj | undefined => {
  if (id >= KEY && id < KEY + MAP_SIZE) return str(shipmentKey(id - KEY));
  if (id >= SHIPMENT && id < SHIPMENT + MAP_SIZE)
    return { cls: `${P}.model.Shipment`, kind: "instance", shallow: 40, fields: [["id", "java.lang.String", { ref: KEY + id - SHIPMENT }], ["weightKg", "double", { prim: String(1 + ((id - SHIPMENT) % 40) / 4) }]] };
};
const obj = (id: number) => graph[id] ?? generated(id);

// Lists and their backing arrays, as the engine reads them: ArrayList elements live in elementData.
const LISTS: Record<number, number[]> = { 0xa020: [0xa101, 0xa102, 0xa104, 0xa105, 0xa101], 0xa050: [0xa102] };
const BACKING: Record<number, number> = { 0xa021: 0xa020, 0xa051: 0xa050 };

export function summary(id: number): ObjectSummary {
  const o = obj(id);
  if (!o) return { id, class_name: "java.lang.Object", kind: "instance", shallow_bytes: 16, length: null, preview: null, first_bytes_hex: null };
  const preview = o.text == null ? null : { text: o.text, truncated: false, masked: !!o.masked, reasons: o.masked ? (["password"] as const).slice() : [], untrusted: true as const };
  return { id, class_name: o.cls, kind: o.kind, shallow_bytes: o.shallow, length: o.length ?? null, preview, first_bytes_hex: null };
}

const value = (v: Val): FieldView["value"] => {
  if (v == null) return { kind: "null", display: "null", ref: null, masked: false, reasons: [], preview: null };
  if ("prim" in v) return { kind: "primitive", display: v.prim, ref: null, masked: false, reasons: [], preview: null };
  return { kind: "ref", display: `@0x${v.ref.toString(16)}`, ref: v.ref, masked: false, reasons: [], preview: summary(v.ref).preview };
};

export function fields(id: number, offset: number, limit: number): { fields: FieldView[]; total: number } {
  // An object array's fields are its elements, `[i]`, as the engine sends them.
  const items = BACKING[id] != null ? LISTS[BACKING[id]] : null;
  const all: [string, string, Val][] = items ? items.map((r, i) => [`[${i}]`, "java.lang.Object", { ref: r }]) : (obj(id)?.fields ?? []);
  const view = all.map(([name, type, v]): FieldView => ({ name, type, value: value(v) }));
  return { fields: view.slice(offset, offset + limit), total: view.length };
}

/** A map or list's contents, paged; null for anything else, like the engine. */
export function entries(id: number, offset: number, limit: number): EntryPage | null {
  const end = (total: number) => Math.min(total, offset + limit);
  if (id === 0xa030)
    return { kind: "map", total: MAP_SIZE, entries: Array.from({ length: Math.max(0, end(MAP_SIZE) - offset) }, (_, k) => ({ index: offset + k, key: value({ ref: KEY + offset + k }), value: value({ ref: SHIPMENT + offset + k }) })) };
  const list = LISTS[id];
  if (!list) return null;
  return { kind: "list", total: list.length, entries: list.slice(offset, end(list.length)).map((r, k) => ({ index: offset + k, key: null, value: value({ ref: r }) })) };
}

export const localRef = (object_id: number): LocalRef => {
  const s = summary(object_id);
  return { object_id, class_name: s.class_name, shallow_bytes: s.shallow_bytes, retained_bytes: null, largest_reachable: null, preview: s.preview };
};

const f = (class_name: string, method: string, source_file: string | null, line: number | null, locals: number[] = []): Frame => ({ class_name, method, source_file, line, native: false, locals });

// 60 frames: app frames with long names and lambdas, library frames in between, a lock wait on top.
const mainFrames: Frame[] = [
  f("java.lang.Object", "wait0", null, null),
  f("java.lang.Object", "wait", "Object.java", 366),
  f(`${P}.sync.ClusterBarrier`, "await", "ClusterBarrier.java", 212, [0xa020]),
  ...Array.from({ length: 50 }, (_, i) =>
    i % 6 === 0
      ? f(`${P}.planner.RoutePlanningHandler`, i % 12 === 0 ? `lambda$planGroupedShipmentsAcrossCarrierZones$${i}` : "resolveUndeliverableParcelsForRegionPartition", "RoutePlanningHandler.java", 100 + i * 9, [0xa080, 0xa010, 0xa101])
      : i % 6 === 3
        ? f(LAMBDA, "accept", null, null, [0xa090])
        : f(`org.springframework.data.repository.core.support.RepositoryMethodInvocationListener${i}`, "invoke", "RepositoryMethodInvocationListener.java", 77 + i),
  ),
  f(`${P}.job.DispatchApp`, "processShipments", "DispatchApp.java", 183, [0xa000, 0xa010, 0xa040, 0xa020, 0xa080]),
  f(`${P}.job.DispatchApp`, "handleBatch", "DispatchApp.java", 143, [0xa000, 0xa010, 0xa030, 0xa090]),
  f(`${P}.job.AbstractDispatchApp`, "handleNormalPriorityShipmentBatch", "AbstractDispatchApp.java", 62, [0xa000, 0xa010]),
  f("com.example.logistics.platform.service.QueueWorker", "consumeEventsWithRetryAndBackoff", "QueueWorker.java", 761, [0xa010, 0xa102, 0xa060, 0xa104, 0xa103, 0xa101]),
  f("com.example.logistics.platform.service.QueueWorker", "main", "QueueWorker.java", 862, [0xa010]),
  f("java.lang.Thread", "run", "Thread.java", 1583),
];

export const threads: ThreadInfo[] = [
  { serial: 1, name: "main", object_id: 0xb001, frames: mainFrames },
  { serial: 2, name: "dispatch-worker-for-customer-example-freight-holdings-emea-partition-0003", object_id: 0xb002, frames: mainFrames.slice(2, 30) },
  { serial: 3, name: "pool-12-thread-3", object_id: 0xb003, frames: mainFrames.slice(40) },
  { serial: 4, name: "J", object_id: 0xb004, frames: [] },
];

export const summaryOverrides = { path: "D:\\Work\\example-dispatch\\dumps\\2026-01-15\\regional-routing-cluster-node-07\\java_pid4242.hprof", objects: 80_000_000, shallow: 3_000_000_000 };

export const extraFinding = {
  id: "duplicate-strings",
  detector: "duplicate-strings",
  severity: "medium",
  title_plain: "1.1 GB is spent on repeated copies of the same text",
  title_expert: "12345678 duplicate java.lang.String copies waste 1.1 GB",
  evidence: [{ kind: "class", class_name: "java.lang.String", instances: 12_345_678, retained_bytes: 1_181_116_006 }],
  retained_bytes: 1_181_116_006,
  fix: { summary: "Intern or deduplicate repeated values.", steps: ["Enable -XX:+UseStringDeduplication."], before: "", after: "" },
};

/** Source for an app class in the stress stacks, built from its frames: each frame's line calls the frame above it. */
export function source(cls: string): string | null {
  const at = mainFrames.flatMap((fr, i) => (fr.class_name === cls && fr.line ? [{ fr, line: fr.line, callee: mainFrames[i - 1] }] : []));
  if (!cls.startsWith("com.example.") || at.length === 0) return null;
  const lines: string[] = Array(Math.max(...at.map((a) => a.line)) + 3).fill("");
  const dot = cls.lastIndexOf(".");
  lines[0] = `package ${cls.slice(0, dot)};`;
  lines[2] = `public class ${cls.slice(dot + 1).split("$")[0]} {`;
  for (const { fr, line, callee } of at) {
    lines[line - 3] ||= `    void ${fr.method}(DispatchContext context) {`;
    lines[line - 1] = `        ${callee ? callee.method.replace(/^lambda\$(\w+)\$\d+$/, "$1") : "work"}(context);`;
    lines[line + 1] ||= "    }";
  }
  lines[lines.length - 1] = "}";
  return lines.join(String.fromCharCode(10));
}
