import type { ThreadOverview } from "../../ipc/types";

const COLOR = { app: "var(--you)", lib: "var(--fw)", jdk: "var(--fg-faint)", oom: "var(--crash)" } as const;

/** One cell per frame, entry point on the left. A single gradient keeps 200-frame stacks to one DOM node. */
export function StackStrip({ strip }: { strip: ThreadOverview["strip"] }) {
  const n = strip.length;
  const cells = [...strip].reverse().map((o) => COLOR[o]);
  const background = n ? `linear-gradient(to right, ${cells.map((c, i) => `${c} ${(100 * i) / n}% ${(100 * (i + 1)) / n}%`).join(", ")})` : undefined;
  return <span className="th-strip" aria-hidden="true" style={{ background }} />;
}
