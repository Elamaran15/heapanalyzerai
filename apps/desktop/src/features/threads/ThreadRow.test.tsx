import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ThreadOverview } from "../../ipc/types";
import { ThreadRow, type ThreadGroup } from "./ThreadRow";

afterEach(cleanup);
const empty = (name: string): ThreadGroup => {
  const rep: ThreadOverview = {
    serial: 1, name, object_id: 1, state: null, daemon: null, pool_key: name, stack_hash: "811c9dc5",
    activity: { kind: "unknown", rule_id: "no-rule", frame_index: null },
    summary: "Running unknown code", plain_summary: "Running unknown code",
    frame_count: 0, app_frame_count: 0, locals_count: 0, first_app_frame: null, is_crash: false, strip: [],
    retained_bytes: null, waiting_on: null, waiters: 0, deadlocked: false,
  };
  return { key: "k", threads: [rep], rep, activity: rep.activity, summary: rep.summary, title: name, openByDefault: false };
};
const row = (g: ThreadGroup, open: boolean) => render(<ThreadRow group={g} dump={null} open={open} onToggle={() => {}} order="entry" onOpenFrame={() => {}} />);

describe("ThreadRow", () => {
  it("a thread with no frames says so, with an empty strip and no tree", () => {
    row(empty("Signal Dispatcher"), true);
    expect(screen.getAllByText("No stack recorded").length).toBeGreaterThan(0);
    expect(screen.queryByRole("tree")).toBeNull();
    expect(document.querySelector<HTMLElement>(".th-strip")!.style.background).toBe("");
  });
  it("a long thread name and its summary can be read in full from their tooltips", () => {
    const name = "dispatch-worker-for-customer-example-freight-holdings-emea-partition-0003-retry-queue";
    row(empty(name), false);
    expect(document.querySelector<HTMLElement>(".th-title")!.title).toBe(name);
    expect(document.querySelector<HTMLElement>(".th-summary")!.title).toBe("No stack recorded");
  });
  it("shows hostile names as text with hidden characters made visible", () => {
    row(empty("<img src=x onerror=alert(1)>\u202E"), false);
    expect(document.querySelector("img")).toBeNull();
    expect(screen.getByText("<img src=x onerror=alert(1)>\\u202E")).toBeTruthy();
  });
  it("shows how much a thread keeps alive", () => {
    const e = empty("worker");
    e.rep.retained_bytes = 2048;
    row(e, false);
    expect(document.querySelector(".th-meta")!.textContent).toContain("2.0 KB kept alive");
  });
  it("says what a waiting thread waits for, and its owner opens that thread", () => {
    const e = empty("worker-1");
    e.rep.waiting_on = { kind: "lock", blocker_id: 5, blocker_class: "java.util.concurrent.locks.ReentrantLock$NonfairSync", lock_name: "ReentrantLock", owner_serial: 9, owner_object: 0x99 };
    e.rep.deadlocked = true;
    const select = vi.fn();
    render(<ThreadRow group={e} dump={null} open onToggle={() => {}} order="entry" onOpenFrame={() => {}} ownerName={(s) => (s === 9 ? "<b>worker-2</b>" : null)} onSelectThread={select} />);
    expect(screen.getByTestId("thread-wait").textContent).toBe("Waiting for a ReentrantLock held by <b>worker-2</b>");
    expect(document.querySelector("b")).toBeNull();
    expect(screen.getByTestId("thread-deadlock").textContent).toBe("Deadlock");
    screen.getByRole("button", { name: "<b>worker-2</b>" }).click();
    expect(select).toHaveBeenCalledWith(9);
  });
  it("counts the threads waiting on this one", () => {
    const e = empty("owner");
    e.rep.waiters = 3;
    row(e, true);
    expect(screen.getByText("3 threads wait on this thread")).toBeTruthy();
  });
  it("a group row shows the whole group's memory, waiters and deadlock", () => {
    const e = empty("pool");
    const second = { ...e.rep, serial: 2, retained_bytes: 2048, waiters: 2, deadlocked: true };
    e.rep.retained_bytes = 2048;
    e.threads = [e.rep, second];
    row(e, true);
    expect(document.querySelector(".th-meta")!.textContent).toContain("4.0 KB kept alive");
    expect(screen.getByTestId("thread-deadlock")).toBeTruthy();
    expect(screen.getByText("2 threads wait on these threads")).toBeTruthy();
  });
});
