import { OfflineBadge } from "../ui/OfflineBadge";
import type { Progress } from "../ipc/types";

export interface StatusItem {
  key: string;
  text: string;
}

/** After a reopen from the saved summary, the full heap loads behind it; `background` is its latest progress. */
export function StatusBar({ items, background = null }: { items: StatusItem[]; background?: Progress | null }) {
  const pct = background?.stage === "background" && background.total > 0 ? Math.min(100, Math.round((background.done / background.total) * 100)) : null;
  return (
    <footer className="shell-status">
      {items.map((i) => (
        <span key={i.key}>{i.text}</span>
      ))}
      {pct != null && <span role="status">Loading the full heap in the background… {pct}%</span>}
      {background?.stage === "background_failed" && <span role="status">Couldn't load the full heap. Reopen the dump to try again.</span>}
      <OfflineBadge />
      <span className="ml-auto">Nothing has left this computer</span>
    </footer>
  );
}
