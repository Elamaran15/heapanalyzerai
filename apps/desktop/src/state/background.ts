import { create } from "zustand";
import type { Progress } from "../ipc/types";

// After a reopen from the saved summary the full heap loads behind it; screens that need it wait on this.
interface BackgroundLoad {
  progress: Progress | null;
  set(p: Progress | null): void;
}

export const useBackgroundLoad = create<BackgroundLoad>()((set) => ({ progress: null, set: (progress) => set({ progress }) }));

/** Percent of the background load, or null when none is running. */
export function backgroundPct(p: Progress | null): number | null {
  return p?.stage === "background" && p.total > 0 ? Math.min(100, Math.round((p.done / p.total) * 100)) : null;
}
