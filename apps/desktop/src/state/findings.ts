import { create } from "zustand";
import { persist, createJSONStorage } from "zustand/middleware";
import { safeStorage } from "./prefs";

// Finding status is a local note per dump (FR-VIEW-02); nothing is written to the engine.
type Dismissed = Record<string, string[]>;
interface FindingStatusState {
  dismissed: Dismissed;
  setDismissed(dump: string, id: string, on: boolean): void;
}

export const useFindingStatus = create<FindingStatusState>()(
  persist(
    (set) => ({
      dismissed: {},
      setDismissed: (dump, id, on) =>
        set((s) => {
          const ids = (s.dismissed[dump] ?? []).filter((x) => x !== id);
          return { dismissed: { ...s.dismissed, [dump]: on ? [...ids, id] : ids } };
        }),
    }),
    {
      name: "heapai.findings",
      storage: createJSONStorage(() => safeStorage),
      // localStorage is untrusted: a wrong shape must not crash Findings, so keep only dump → string[] entries.
      merge: (persisted, current) => ({ ...current, dismissed: sanitizeDismissed((persisted as { dismissed?: unknown } | null)?.dismissed) }),
    },
  ),
);

export function sanitizeDismissed(raw: unknown): Dismissed {
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return {};
  return Object.fromEntries(
    Object.entries(raw).filter((e): e is [string, string[]] => Array.isArray(e[1]) && e[1].every((x) => typeof x === "string")),
  );
}
