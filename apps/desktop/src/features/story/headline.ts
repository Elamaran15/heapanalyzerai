import type { NavTarget } from "../../app/router";
import type { Finding, Frame, Origin, Report, ThreadOverview } from "../../ipc/types";
import type { Mode } from "../../state/prefs";
import { shortType } from "../values/describe";

/** `target`: where the step's link goes, when it has one. */
export interface NextStep { text: string; evidence: string; source: "dump" | "ai"; target?: NavTarget }

export const where = (f: Frame) => `${f.class_name.slice(f.class_name.lastIndexOf(".") + 1)}.${f.method}`;

// `largeLocal` ("512 MB") is the size of the biggest local on the last line of your code, when the engine could report it.
/**
 * The crash site with its "your code" frame as the crash thread's stack labels it now, so your setting and your
 * sources count. Until those labels load, or when no frame is yours, it keeps the engine's pick.
 */
export function withAppFrame(c: Report["crash_site"], origins: Origin[] | undefined): Report["crash_site"] {
  if (!c || !origins) return c;
  const oom = (f: Frame) => f.method === "<init>" && /(^|\.)OutOfMemoryError$/.test(f.class_name);
  const i = origins.findIndex((o, k) => o === "app" && !!c.frames[k] && !oom(c.frames[k]));
  return i < 0 ? c : { ...c, frame_index: i };
}

/**
 * The crash thread only tripped over a heap that was already full: other threads run your code, but none of its
 * frames is yours (a pool or library thread allocating a little). Unknown "your code" (no thread has any) is never one.
 */
export function isBystander(origins: Origin[] | undefined, overview: { app_frame_count: number }[]): boolean {
  return !!origins && origins.length > 0 && !origins.includes("app") && overview.some((o) => o.app_frame_count > 0);
}

/** The first holder worth naming: a class loader keeps every static field alive, so it never explains a leak. */
export const pickHolder = <T extends { class_name: string }>(rows: T[]): T | undefined =>
  rows.find((r) => !/[.$]\w*ClassLoader$/.test(r.class_name));

// `topFinding` / `topHolder`: for a dump with no crash thread, the largest finding (it names the leak) or else the
// object keeping the most memory alive (both absent until analysed).
export function headline(report: Report, overview: ThreadOverview[], mode: Mode, opts: { largeLocal?: string; largeNoun?: "buffer" | "object"; topHolder?: { cls: string; pct: number }; topFinding?: { title: string; pct: number }; bystander?: boolean } = {}): string {
  const c = report.crash_site;
  if (c && opts.bystander) {
    const f = opts.topFinding;
    const h = opts.topHolder;
    const held = f ? `${f.title.replace(/\.$/, "")} (${f.pct}% of the heap)` : h ? `${shortType(h.cls)} keeps ${h.pct}% of the heap alive` : null;
    const lead = `${c.thread} ran out of memory in library code (${where(c.frames[c.frame_index])})`;
    return held ? `${lead}, but the memory is held elsewhere: ${held}.` : `${lead}; none of its frames is your code.`;
  }
  if (!c) {
    const f = opts.topFinding;
    if (f) return `No thread ran out of memory. The largest finding: ${f.title.replace(/\.$/, "")} (${f.pct}% of the heap).`;
    const h = opts.topHolder;
    return h ? `No thread ran out of memory. The biggest holder is ${shortType(h.cls)}, keeping ${h.pct}% of the heap alive.` : "No thread ran out of memory when this dump was taken.";
  }
  const at = where(c.frames[c.frame_index]);
  const big = opts.largeLocal;
  const noun = opts.largeNoun ?? "object"; // "buffer" only for arrays
  if (mode === "expert") return big ? `${c.thread} ran out of memory while ${at} was ${noun === "buffer" ? "growing" : "holding"} a ${big} ${noun}.` : `${c.thread} ran out of memory in ${at}.`;
  const pool = overview.find((o) => o.serial === c.thread_serial)?.pool_key ?? c.thread;
  return big
    ? `A job on the “${pool}” threads ran out of memory while ${noun === "buffer" ? `copying data into one ${big} block of memory` : `holding one ${big} object`}.`
    : `A job on the “${pool}” threads ran out of memory in ${at}.`;
}

/** Where a finding's next step opens: the file of a field it cites (outer class), else an object it cites. */
export function findingTarget(f: Finding): NavTarget | undefined {
  for (const c of f.evidence) if (c.kind === "field") return { file: c.class_name.split("$")[0] };
  for (const c of f.evidence) if (c.kind === "object") return { object: c.id };
  return undefined;
}

export function nextSteps(
  report: Report,
  _overview: ThreadOverview[],
  extra: {
    topHolder?: { cls: string; size: string; id: number };
    topFinding?: { title: string; target?: NavTarget };
    bystander?: boolean;
    /** The thread running your code that keeps the most alive, opened at its last frame of your code. */
    yourThread?: { label: string; size: string | null; serial: number; frame: number };
  } = {},
): NextStep[] {
  const c = report.crash_site;
  if (c && extra.bystander) {
    const { topHolder: h, topFinding: f, yourThread: t } = extra;
    return [
      ...(f ? [{ text: `Start with the largest finding: ${f.title}`, evidence: "The largest finding in this dump.", source: "dump" as const, ...(f.target ? { target: f.target } : {}) }] : []),
      // A size not worked out yet is left out, never shown as 0 B.
      ...(t ? [{ text: t.size ? `Follow your code on ${t.label}: it keeps ${t.size} alive.` : `Follow your code on ${t.label}.`, evidence: t.size ? "Of the threads running your code, this one keeps the most memory alive." : "Of the threads running your code, this one runs the most of it.", source: "dump" as const, target: { thread: t.serial, frame: t.frame } }] : []),
      ...(h ? [{ text: `Look at ${shortType(h.cls)}: it keeps ${h.size} alive.`, evidence: "Largest retained size in the dump", source: "dump" as const, target: { object: h.id } }] : []),
      {
        text: `${c.thread} only tripped over the full heap: none of its frames is your code, so the fix is not there.`,
        evidence: "Its stack is library and JDK code; other threads run your code.",
        source: "dump",
      },
    ];
  }
  if (!c) {
    const { topHolder: h, topFinding: f } = extra;
    // The finding leads, as in the headline; the holder is the next place to look.
    return [
      ...(f ? [{ text: `Start with the largest finding: ${f.title}`, evidence: "The largest finding in this dump.", source: "dump" as const, ...(f.target ? { target: f.target } : {}) }] : []),
      ...(h ? [{ text: `${f ? "Then look" : "Look"} at ${shortType(h.cls)}: it keeps ${h.size} alive.`, evidence: "Largest retained size in the dump", source: "dump" as const, target: { object: h.id } }] : []),
      {
        text: "Capture the next dump when memory runs out: start the JVM with -XX:+HeapDumpOnOutOfMemoryError.",
        evidence: "No thread in this dump was running out of memory, so it was probably taken on demand.",
        source: "dump",
      },
    ];
  }
  const f = c.frames[c.frame_index];
  const pkg = f.class_name.slice(0, Math.max(0, f.class_name.lastIndexOf(".")));
  return [
    {
      text: `Start with ${where(f)}${f.line ? `, line ${f.line}` : ""}.`,
      evidence: `Crash site ${c.certainty}; this is the last line of your code on the crashed stack.`,
      source: "dump",
    },
    ...(pkg ? [{ text: `Send this to the owners of ${pkg}.`, evidence: "The last frame of your code is in that package.", source: "dump" as const }] : []),
  ];
}

/** The thread the crash site names; a "likely" crash (an allocation frame, no OutOfMemoryError on the stack) has no `is_crash` thread. */
export const crashThreadSerial = (crash: Report["crash_site"]): number | null =>
  crash?.thread_serial ?? null;
