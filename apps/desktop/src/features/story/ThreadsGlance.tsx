import { Term } from "../../ui/Term";
import type { NavTarget } from "../../app/router";
import type { ActivityKind, ThreadOverview } from "../../ipc/types";

const LABEL: Record<ActivityKind, string> = {
  crashed: "Crashed",
  allocating: "Allocating memory",
  waiting_db: "Waiting for the database",
  waiting_network: "Waiting for the network",
  idle_pool: "Idle in a pool",
  waiting_lock: "Waiting on a lock",
  blocked: "Blocked",
  sleeping: "Sleeping",
  running: "Running your code",
  jvm: "JVM housekeeping",
  unknown: "Other",
};

export function ThreadsGlance({ overview, go }: { overview: ThreadOverview[]; go(t: NavTarget): void }) {
  const groups = new Map<ActivityKind, ThreadOverview[]>();
  for (const o of overview) groups.set(o.activity.kind, [...(groups.get(o.activity.kind) ?? []), o]);
  return (
    <section className="sec">
      <h2>Threads when the dump was written</h2>
      <p className="faint">
        Grouped by <Term id="thread-state">thread state</Term>.
      </p>
      {[...groups].map(([kind, list]) => (
        <button key={kind} type="button" className="tg" onClick={() => go({ thread: list[0].serial })}>
          <span>{LABEL[kind]}</span>
          <span className="faint">{list.length}</span>
        </button>
      ))}
    </section>
  );
}
