import { tinykeys } from "tinykeys";
import { commands } from "./commands";

/** Binds every registered command that has `keys`. Call again after registering more; returns the unbinder. */
export function installKeymap(target: Window | HTMLElement = window): () => void {
  const map: Record<string, (e: KeyboardEvent) => void> = {};
  for (const c of commands()) {
    for (const k of c.keys?.split("|") ?? []) {
      map[k] = (e) => {
        // Monaco (own chords) and the open palette keep their keys; plain inputs too, except for commands that opt in.
        const t = e.target as Element | null;
        if (t?.closest?.("[cmdk-root], .monaco-editor")) return;
        if (!c.inInput && t?.closest?.("input, select, textarea, [contenteditable]")) return;
        if (c.when && !c.when()) return;
        e.preventDefault();
        c.run();
      };
    }
  }
  // tinykeys skips events from form fields by default; the guard above decides that per command instead.
  return tinykeys(target, map, { ignore: (e) => e.repeat || e.isComposing });
}
