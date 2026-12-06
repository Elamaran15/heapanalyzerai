import { create } from "zustand";

// The Memory view's filter and pane live here so a class citation elsewhere can open Memory filtered to it.
interface MemoryViewState {
  filter: string;
  pane: "classes" | "dominators";
  setFilter(f: string): void;
  setPane(p: "classes" | "dominators"): void;
  reset(): void;
}

export const useMemoryView = create<MemoryViewState>()((set) => ({
  filter: "",
  pane: "classes",
  setFilter: (filter) => set({ filter }),
  setPane: (pane) => set({ pane }),
  reset: () => set({ filter: "", pane: "classes" }),
}));
