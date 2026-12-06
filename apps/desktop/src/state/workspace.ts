import { create } from "zustand";
import { persist, createJSONStorage } from "zustand/middleware";
import type { NavTarget } from "../app/router";
import { safeStorage } from "./prefs";

export interface Tab {
  id: string;
  kind: "story" | "threads" | "thread" | "file" | "memory" | "ai" | "ai-report" | "glossary" | "findings" | "finding";
  title: string;
  ref?: NavTarget;
}

interface WorkspaceState {
  tabs: Tab[];
  active: string;
  /** Panel sizes in percent, in panel order, keyed by group id. */
  sizes: Record<string, number[]>;
  open(tab: Tab): void;
  close(id: string): void;
  activate(id: string): void;
  setSizes(group: string, sizes: number[]): void;
  /** Back to the single story tab (a new dump was opened); layout sizes stay. */
  reset(): void;
}

/** Persisted sizes come from localStorage, so treat them as untrusted: finite, positive, summing to ~100. */
export function sanitizeSizes(raw: unknown, count: number): number[] | undefined {
  if (!Array.isArray(raw) || raw.length !== count) return undefined;
  if (!raw.every((n) => typeof n === "number" && Number.isFinite(n) && n >= 0 && n <= 100)) return undefined;
  const sum = raw.reduce((a: number, b: number) => a + b, 0);
  return sum > 0 ? raw.map((n: number) => (n * 100) / sum) : undefined;
}

const STORY: Tab = { id: "story", kind: "story", title: "Incident story" };

export const useWorkspace = create<WorkspaceState>()(
  persist(
    (set) => ({
      tabs: [STORY],
      active: STORY.id,
      sizes: {},
      open: (tab) =>
        set((s) => ({
          tabs: s.tabs.some((t) => t.id === tab.id) ? s.tabs.map((t) => (t.id === tab.id ? { ...t, ...tab } : t)) : [...s.tabs, tab],
          active: tab.id,
        })),
      close: (id) =>
        set((s) => {
          const i = s.tabs.findIndex((t) => t.id === id);
          if (i < 0) return s;
          const tabs = s.tabs.filter((t) => t.id !== id);
          // Closing the active tab moves to its right neighbour, else the left one.
          const active = s.active === id ? (tabs[Math.min(i, tabs.length - 1)]?.id ?? "") : s.active;
          return { tabs, active };
        }),
      activate: (active) => set((s) => (s.tabs.some((t) => t.id === active) ? { active } : s)),
      setSizes: (group, sizes) => set((s) => ({ sizes: { ...s.sizes, [group]: sizes } })),
      reset: () => set({ tabs: [STORY], active: STORY.id }),
    }),
    {
      name: "heapai.workspace",
      storage: createJSONStorage(() => safeStorage),
      // Only layout is remembered; tabs refer to a dump and start fresh each session.
      partialize: ({ sizes }) => ({ sizes }),
    },
  ),
);
