import { useCallback, useLayoutEffect, useMemo, useSyncExternalStore } from "react";
import { create } from "zustand";
import { persist, createJSONStorage, type StateStorage } from "zustand/middleware";

export type ThemePref = "dark" | "light" | "system";
export type Mode = "plain" | "expert";
export type StackOrder = "entry" | "newest";

interface PrefsState {
  theme: ThemePref;
  mode: Mode;
  stackOrder: StackOrder;
  setTheme(t: ThemePref): void;
  setMode(m: Mode): void;
  setStackOrder(o: StackOrder): void;
}

// localStorage can throw (private mode, blocked storage); fall back to in-memory defaults.
export const safeStorage: StateStorage = {
  getItem: (k) => {
    try {
      return localStorage.getItem(k);
    } catch {
      return null;
    }
  },
  setItem: (k, v) => {
    try {
      localStorage.setItem(k, v);
    } catch {
      /* ignore */
    }
  },
  removeItem: (k) => {
    try {
      localStorage.removeItem(k);
    } catch {
      /* ignore */
    }
  },
};

export const usePrefs = create<PrefsState>()(
  persist(
    (set) => ({
      theme: "system",
      mode: "expert",
      stackOrder: "entry",
      setTheme: (theme) => set({ theme }),
      setMode: (mode) => set({ mode }),
      setStackOrder: (stackOrder) => set({ stackOrder }),
    }),
    {
      name: "heapai.prefs",
      storage: createJSONStorage(() => safeStorage),
      partialize: ({ theme, mode, stackOrder }) => ({ theme, mode, stackOrder }),
    },
  ),
);

const DARK_QUERY = "(prefers-color-scheme: dark)";

export function resolveTheme(pref: ThemePref, systemDark: boolean): "dark" | "light" {
  return pref === "system" ? (systemDark ? "dark" : "light") : pref;
}

function getMq(): MediaQueryList | null {
  return typeof window !== "undefined" && window.matchMedia ? window.matchMedia(DARK_QUERY) : null;
}

/** Resolved theme, following the preference and the OS setting live. */
export function useResolvedTheme(): "dark" | "light" {
  const pref = usePrefs((s) => s.theme);
  const mq = useMemo(getMq, []); // one MediaQueryList per mount, so the subscription is stable
  const subscribe = useCallback(
    (cb: () => void) => {
      mq?.addEventListener("change", cb);
      return () => mq?.removeEventListener("change", cb);
    },
    [mq],
  );
  const systemDark = useSyncExternalStore(subscribe, () => mq?.matches ?? true, () => true);
  return resolveTheme(pref, systemDark);
}

/** Sets <html data-theme> before first paint so tokens are defined from the start. */
export function applyThemeNow(): void {
  document.documentElement.dataset.theme = resolveTheme(usePrefs.getState().theme, getMq()?.matches ?? true);
}

/** Keeps `<html data-theme>` in sync. Mount once near the root. */
export function useApplyTheme(): "dark" | "light" {
  const resolved = useResolvedTheme();
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = resolved;
  }, [resolved]);
  return resolved;
}
