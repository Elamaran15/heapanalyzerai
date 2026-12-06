import { visibleText } from "../../ipc/escape";
import type { ThreadOverview, Wait } from "../../ipc/types";
import type { ThreadGroup } from "./ThreadRow";

/** Threads share a row only when the row's wait line is true for all of them; a deadlocked thread always gets its own. */
export const groupKey = (t: ThreadOverview) =>
  t.deadlocked ? `deadlock:${t.serial}` : `${t.activity.kind === "jvm" ? "jvm" : t.stack_hash}|${t.waiting_on?.blocker_id ?? ""}`;

/** What a group keeps alive in total (thread retained sets are disjoint); null while no size is known. */
export function keptOf(g: ThreadGroup): number | null {
  const known = g.threads.filter((t) => t.retained_bytes != null);
  return known.length ? known.reduce((a, t) => a + t.retained_bytes!, 0) : null;
}

export type ThreadOrder = "activity" | "memory";

/** The wait line in three parts, so the owner's name can be a button. `ownerName` is null when the owner is not listed. */
export function waitText(w: Wait, ownerName: string | null): { before: string; owner: string | null; after: string } {
  const lock = visibleText(w.lock_name).text;
  const known = w.owner_object != null;
  const by = (what: string, verb: string, missing: string) =>
    ownerName != null
      ? { before: `Waiting for a ${what} ${verb} `, owner: ownerName, after: "" }
      : { before: `Waiting for a ${what}${known ? ` ${verb} an unlisted thread` : ` (${missing} not recorded)`}`, owner: null, after: "" };
  switch (w.kind) {
    case "lock":
      return by(lock, "held by", "owner");
    case "future":
      return by("FutureTask", "run by", "runner");
    case "condition":
      return { before: "Waiting for a signal on a condition", owner: null, after: "" };
    default:
      return { before: `Waiting on a ${lock}`, owner: null, after: "" };
  }
}

/** "memory": largest kept-alive first, groups with no size yet last; "activity" keeps the given order. */
export function sortGroups(groups: ThreadGroup[], order: ThreadOrder): ThreadGroup[] {
  if (order === "activity") return groups;
  const size = (g: ThreadGroup) => keptOf(g) ?? -1;
  return [...groups].sort((a, b) => size(b) - size(a));
}
