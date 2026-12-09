import { backgroundPct, useBackgroundLoad } from "../state/background";

/** "Loading…", or why it is slow: the answer needs the full heap, still loading behind the saved summary. */
export function Waiting({ text = "Loading…" }: { text?: string }) {
  const pct = backgroundPct(useBackgroundLoad((s) => s.progress));
  return <>{pct == null ? text : `This needs the full heap, which is still loading (${pct}%).`}</>;
}
