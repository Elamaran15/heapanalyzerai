import type { Frame, ThreadInfo } from "../../ipc/types";
import { isOom, origin } from "./frames";

export type ActivityKind =
  | "crashed" | "allocating" | "waiting_db" | "waiting_network" | "idle_pool" | "waiting_lock"
  | "blocked" | "sleeping" | "running" | "jvm" | "unknown";
export interface Activity { kind: ActivityKind; rule_id: string; frame_index: number | null }

// Table-driven so the Rust port (task 4.1) is mechanical. Frames are newest-first.
const JVM_THREADS = /^(Reference Handler|Finalizer|Signal Dispatcher|Common-Cleaner|Notification Thread|Attach Listener|Service Thread|Monitor Deflation Thread|C[12] CompilerThread\d*|VM (Thread|Periodic Task Thread)|G1 .*|GC Thread#\d+)$/;
// Blocking socket-read frames across JDK 8-21 (socketRead0, Net.poll under NioSocketImpl.park, ...); accept/select are not reads.
const SOCK_READ = /^(sun\.nio\.ch\.Net\.poll|sun\.nio\.ch\.NioSocketImpl\.(park|timedRead|implRead|read)|sun\.nio\.ch\.SocketChannelImpl\.(read|implRead)|sun\.nio\.ch\.SocketDispatcher\.read0?|java\.net\.SocketInputStream\.(socketRead0|read)|java\.net\.Socket\$SocketInputStream\.read)$/;
const DRIVERS: [RegExp, string][] = [
  [/^org\.postgresql\./, "PostgreSQL"],
  [/^(com\.mysql\.|com\.mysql\.cj\.)/, "MySQL"],
  [/^org\.mariadb\./, "MariaDB"],
  [/^oracle\.jdbc\./, "Oracle"],
  [/^com\.microsoft\.sqlserver\./, "SQL Server"],
];
const same = (f: Frame | undefined, c: string, m: RegExp) => !!f && f.class_name === c && m.test(f.method);
const has = (t: ThreadInfo, pred: (f: Frame) => boolean) => t.frames.some(pred);

// shortcut: no thread-state data yet (needs engine threadStatus, spec section 11), so "blocked" never fires; upgrade in task 4.1.
export function classify(t: ThreadInfo, appPackages: string[]): Activity {
  const fs = t.frames;
  const firstApp = fs.findIndex((f) => origin(f, appPackages) === "app" && !isOom(f));
  const app = firstApp < 0 ? null : firstApp;
  if (JVM_THREADS.test(t.name)) return { kind: "jvm", rule_id: "jvm-thread-name", frame_index: null };
  const oom = fs.findIndex(isOom);
  if (oom >= 0) return { kind: "crashed", rule_id: "oom-init-on-stack", frame_index: app ?? oom };
  const sock = fs.slice(0, 6).findIndex((f) => SOCK_READ.test(`${f.class_name}.${f.method}`));
  if (sock >= 0) {
    // The driver must sit deeper than the socket read.
    const db = fs.some((f, i) => i > sock && DRIVERS.some(([re]) => re.test(f.class_name)));
    return db
      ? { kind: "waiting_db", rule_id: "socket-read-under-jdbc-driver", frame_index: app }
      : { kind: "waiting_network", rule_id: "socket-read", frame_index: app };
  }
  const parked = same(fs[0], "jdk.internal.misc.Unsafe", /^park/) || same(fs[0], "java.util.concurrent.locks.LockSupport", /^park/);
  if (
    parked &&
    has(t, (f) => /BlockingQueue$/.test(f.class_name) && /^(take|poll)$/.test(f.method)) &&
    has(t, (f) => f.class_name === "java.util.concurrent.ThreadPoolExecutor" && f.method === "getTask")
  ) return { kind: "idle_pool", rule_id: "park-in-queue-take-under-getTask", frame_index: null };
  if (parked || fs.slice(0, 3).some((f) => same(f, "java.lang.Object", /^wait/))) {
    return { kind: "waiting_lock", rule_id: "object-wait-or-park", frame_index: app };
  }
  if (fs.slice(0, 3).some((f) => same(f, "java.lang.Thread", /^sleep/))) return { kind: "sleeping", rule_id: "thread-sleep", frame_index: app };
  if (app === 0) return { kind: "running", rule_id: "app-frame-on-top", frame_index: app };
  return { kind: "unknown", rule_id: "no-rule", frame_index: fs.length ? 0 : null };
}

const simple = (c: string) => c.slice(c.lastIndexOf(".") + 1);
const where = (f: Frame | undefined) => (f ? `${simple(f.class_name)}.${f.method}` : "unknown code");

// shortcut: frame.locals are bare object ids with no sizes, so callers pass `largeLocal` (e.g. "512 MB buffer")
// only once the engine reports local sizes; until then crashes read "Ran out of memory in X". Upgrade in task 4.1.
export function summarize(t: ThreadInfo, a: Activity, mode: "plain" | "expert", opts: { largeLocal?: string } = {}): string {
  const at = where(a.frame_index === null ? undefined : t.frames[a.frame_index]);
  switch (a.kind) {
    case "crashed":
    case "allocating":
      if (!opts.largeLocal) return `Ran out of memory in ${at}`;
      return mode === "plain"
        ? `Ran out of memory while copying data into one ${opts.largeLocal} block in ${at}`
        : `Was growing a ${opts.largeLocal} in ${at} when memory ran out`;
    case "waiting_db": {
      const d = DRIVERS.find(([re]) => t.frames.some((f) => re.test(f.class_name)))![1];
      return `Waiting for a database response (${d}) in ${at}`;
    }
    case "waiting_network": return `Waiting for a network response in ${at}`;
    case "idle_pool": return `Idle, waiting for work in the ${poolKey(t.name)} pool`;
    case "waiting_lock": return `Waiting on a lock in ${at}`;
    case "blocked": return "Blocked, waiting for a lock held by another thread";
    case "sleeping": return `Sleeping in ${at}`;
    case "running": return `Running ${at}`;
    case "jvm": return "JVM housekeeping threads, no application code";
    // No rule matched and HPROF records no thread state, so name the top frame without claiming one.
    case "unknown": return `In ${where(t.frames[0])}`;
  }
}

export const poolKey = (name: string) => name.replace(/[-_ #]?\d+$/, "") || name;

// FNV-1a over class.method:line; locals excluded so threads with the same code path group together.
export function stackHash(t: ThreadInfo): string {
  let h = 0x811c9dc5;
  for (const ch of t.frames.map((f) => `${f.class_name}.${f.method}:${f.line ?? -1}`).join("|")) {
    h = Math.imul(h ^ ch.charCodeAt(0), 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, "0");
}
