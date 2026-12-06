import { describe, expect, it } from "vitest";
import type { ThreadOverview, Wait } from "../../ipc/types";
import { groupKey, keptOf, sortGroups, waitText } from "./waits";
import type { ThreadGroup } from "./ThreadRow";

const w = (kind: Wait["kind"], owner: number | null, lock_name = "ReentrantLock"): Wait => ({
  kind, blocker_id: 1, blocker_class: "x", lock_name, owner_serial: owner, owner_object: owner == null ? null : 99,
});
const line = (p: ReturnType<typeof waitText>) => `${p.before}${p.owner ?? ""}${p.after}`;

describe("waitText", () => {
  it("names the lock and its owner", () => {
    expect(line(waitText(w("lock", 7), "worker-3"))).toBe("Waiting for a ReentrantLock held by worker-3");
    expect(waitText(w("lock", 7), "worker-3").owner).toBe("worker-3");
  });
  it("says when the dump records no owner", () => {
    expect(line(waitText(w("lock", null, "CountDownLatch"), null))).toBe("Waiting for a CountDownLatch (owner not recorded)");
  });
  it("names an owner that is not in the list as unlisted", () => {
    const p = waitText({ ...w("lock", null), owner_object: 99 }, null);
    expect(line(p)).toBe("Waiting for a ReentrantLock held by an unlisted thread");
    expect(p.owner).toBeNull();
  });
  it("describes a task, a condition and anything else", () => {
    expect(line(waitText(w("future", 2), "pool-1"))).toBe("Waiting for a FutureTask run by pool-1");
    expect(line(waitText(w("future", null), null))).toBe("Waiting for a FutureTask (runner not recorded)");
    expect(line(waitText(w("condition", null), null))).toBe("Waiting for a signal on a condition");
    expect(line(waitText(w("other", null, "Phaser"), null))).toBe("Waiting on a Phaser");
  });
  it("escapes hidden characters in the lock name", () => {
    expect(line(waitText(w("other", null, "Ev‮il"), null))).toBe("Waiting on a Ev\\u202Eil");
  });
});

const t = (retained: number | null) => ({ retained_bytes: retained }) as ThreadOverview;
const g = (key: string, ...retained: (number | null)[]): ThreadGroup =>
  ({ key, rep: t(retained[0]), threads: retained.map(t) }) as unknown as ThreadGroup;

describe("sortGroups", () => {
  it("keeps the given order by activity", () => {
    expect(sortGroups([g("a", 1), g("b", 9)], "activity").map((x) => x.key)).toEqual(["a", "b"]);
  });
  it("puts the largest memory first and unknown sizes last", () => {
    expect(sortGroups([g("a", null), g("b", 5), g("c", 9)], "memory").map((x) => x.key)).toEqual(["c", "b", "a"]);
  });
});

describe("grouping", () => {
  const th = (serial: number, extra: Partial<ThreadOverview>) =>
    ({ serial, stack_hash: "h", activity: { kind: "waiting_lock" }, waiting_on: null, deadlocked: false, ...extra }) as ThreadOverview;
  it("gives each deadlocked thread its own row", () => {
    expect(groupKey(th(1, { deadlocked: true }))).not.toBe(groupKey(th(2, { deadlocked: true })));
    expect(groupKey(th(1, { deadlocked: true }))).not.toBe(groupKey(th(3, {})));
  });
  it("keeps same-stack threads apart when they wait on different blockers", () => {
    expect(groupKey(th(1, { waiting_on: w("lock", 7) }))).toBe(groupKey(th(2, { waiting_on: w("lock", 8) })));
    expect(groupKey(th(1, { waiting_on: w("lock", 7) }))).not.toBe(groupKey(th(2, { waiting_on: { ...w("lock", 7), blocker_id: 2 } })));
  });
  it("sums what a group keeps alive, and ranks a big pool above one thread", () => {
    expect(keptOf(g("pool", 10, 10, null))).toBe(20);
    expect(keptOf(g("x", null))).toBeNull();
    expect(sortGroups([g("one", 15), g("pool", 10, 10)], "memory").map((x) => x.key)).toEqual(["pool", "one"]);
  });
});
