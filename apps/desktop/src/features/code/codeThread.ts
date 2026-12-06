type T = { serial: number; app_frame_count: number; retained_bytes: number | null };

const byKept = <X extends T>(a: X, b: X) => (b.retained_bytes ?? 0) - (a.retained_bytes ?? 0);

/** Threads worth reading in the Code view: those running your code (most kept alive first), then the crash thread. */
export function yourCodeThreads<X extends T>(threads: X[], crashSerial: number | null): X[] {
  const mine = threads.filter((t) => t.app_frame_count > 0).sort(byKept);
  const crash = threads.find((t) => t.serial === crashSerial);
  return crash && !mine.includes(crash) ? [...mine, crash] : mine;
}

/**
 * The thread the Code view opens on: the crash thread when it runs your code, else the thread running your code
 * that keeps the most alive (a crash thread with none of your code only tripped over the full heap).
 */
export function codeThread<X extends T>(threads: X[], crashSerial: number | null): X | undefined {
  const crash = threads.find((t) => t.serial === crashSerial);
  if (crash && crash.app_frame_count > 0) return crash;
  return threads.filter((t) => t.app_frame_count > 0).sort(byKept)[0] ?? crash ?? threads[0];
}
