import { create } from "zustand";
import type { NavTarget } from "../app/router";

// The one selection every view reads and writes, with a back/forward history (Alt+Left/Right).
interface SelectionState extends NavTarget {
  past: NavTarget[];
  future: NavTarget[];
  select(t: NavTarget): void;
  back(): void;
  forward(): void;
  reset(): void;
}

const same = (a: NavTarget, b: NavTarget) =>
  a.thread === b.thread && a.frame === b.frame && a.object === b.object && a.file === b.file && a.line === b.line && a.path === b.path;
const current = (s: NavTarget): NavTarget => {
  const t: NavTarget = {};
  if (s.thread != null) t.thread = s.thread;
  if (s.frame != null) t.frame = s.frame;
  if (s.object != null) t.object = s.object;
  if (s.file != null) t.file = s.file;
  if (s.line != null) t.line = s.line;
  if (s.path != null) t.path = s.path;
  return t;
};
// A target replaces the whole selection, so fields from the previous one never leak in.
const blank = { thread: undefined, frame: undefined, object: undefined, file: undefined, line: undefined, path: undefined };
const HISTORY = 100;

export const useSelection = create<SelectionState>()((set, get) => ({
  past: [],
  future: [],
  reset: () => set({ ...blank, past: [], future: [] }),
  select: (t) => {
    const s = get();
    if (same(current(s), t)) return;
    set({ ...blank, ...t, past: [...s.past, current(s)].slice(-HISTORY), future: [] });
  },
  back: () => {
    const s = get();
    const prev = s.past[s.past.length - 1];
    if (!prev) return;
    set({ ...blank, ...prev, past: s.past.slice(0, -1), future: [current(s), ...s.future] });
  },
  forward: () => {
    const s = get();
    const next = s.future[0];
    if (!next) return;
    set({ ...blank, ...next, past: [...s.past, current(s)], future: s.future.slice(1) });
  },
}));
