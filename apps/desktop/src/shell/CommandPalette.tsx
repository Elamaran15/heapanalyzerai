import { Command } from "cmdk";
import { useEffect, useState } from "react";
import { create } from "zustand";
import { commands, formatKeys } from "../app/commands";
import type { SearchHit, SearchScope } from "../ipc/api";
import { visibleText } from "../ipc/escape";
import { useSearch } from "../ipc/queries";
import { Waiting } from "../ui/Waiting";

const usePalette = create<{ open: boolean; set(o: boolean): void }>((set) => ({ open: false, set: (open) => set({ open }) }));
// Radix only restores focus to a Trigger, and the palette has none, so remember the opener ourselves.
let opener: HTMLElement | null = null;
export const openPalette = () => {
  if (usePalette.getState().open) return;
  opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  usePalette.setState({ open: true });
};

const has = (text: string, q: string) => text.toLowerCase().includes(q);
const SCOPES: Record<string, SearchScope[]> = { "@": ["thread"], "#": ["class"], "": ["thread", "frame", "class", "file", "symbol"] };

export interface PaletteProps {
  dump: string | null;
  onHit(h: SearchHit): void;
}

/** `>` commands, `@` threads, `#` classes; with no prefix the engine's `search` covers everything. Hits are heap data: React text only. */
export function CommandPalette({ dump, onHit }: PaletteProps) {
  const { open, set } = usePalette();
  const [text, setText] = useState("");
  const prefix = "@#>".includes(text[0] ?? " ") ? text[0] : "";
  const q = (prefix ? text.slice(1) : text).trim();
  const [typed, setTyped] = useState("");
  useEffect(() => {
    const t = setTimeout(() => setTyped(q), 150);
    return () => clearTimeout(t);
  }, [q]);
  const close = () => set(false);
  const pick = (f: () => void) => () => {
    close();
    f();
  };

  const cmds = !prefix || prefix === ">" ? commands().filter((c) => (!c.when || c.when()) && has(c.title, q.toLowerCase())) : [];
  const search = useSearch(dump, prefix === ">" ? "" : typed, SCOPES[prefix] ?? SCOPES[""]);
  const hits = search.data ?? [];
  // Still waiting (or the debounce has not fired yet): not an answer, so not "No matches".
  const searching = search.isFetching || (prefix !== ">" && q !== typed);

  return (
    <Command.Dialog
      open={open}
      onOpenChange={(o) => {
        set(o);
        if (!o) {
          setText("");
          // After Radix's own focus handling has run.
          setTimeout(() => opener?.isConnected && opener.focus());
        }
      }}
      label="Command palette"
      shouldFilter={false}
      loop
      overlayClassName="palette-overlay"
      contentClassName="palette"
    >
      <Command.Input value={text} onValueChange={setText} placeholder="Type > for commands, @ for threads, # for classes" aria-label="Search" />
      <Command.List>
        {searching && cmds.length === 0 && hits.length === 0 ? (
          <Command.Loading>
            <Waiting text="Searching…" />
          </Command.Loading>
        ) : (
          <Command.Empty>No matches</Command.Empty>
        )}
        {cmds.length > 0 && (
          <Command.Group heading="Commands">
            {cmds.map((c) => (
              <Command.Item key={c.id} value={`cmd:${c.id}`} onSelect={pick(c.run)}>
                <span>{c.title}</span>
                {c.keys && <kbd>{formatKeys(c.keys)}</kbd>}
              </Command.Item>
            ))}
          </Command.Group>
        )}
        {hits.length > 0 && (
          <Command.Group heading="Results">
            {hits.map((h, i) => (
              <Command.Item key={i} value={`hit:${i}`} onSelect={pick(() => onHit(h))}>
                <span className="truncate">{visibleText(h.label).text}</span>
                <span className="muted truncate">{visibleText(h.detail).text}</span>
              </Command.Item>
            ))}
          </Command.Group>
        )}
      </Command.List>
    </Command.Dialog>
  );
}
