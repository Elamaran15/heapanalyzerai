export interface Command {
  id: string;
  title: string;
  /** tinykeys syntax (`$mod+Shift+KeyC`); `|` separates alternative bindings. */
  keys?: string;
  run(): void;
  /** Still fires while focus is in a plain text input (the palette opener must). */
  inInput?: boolean;
  /** Hidden from the palette and ignored by the shortcut when it returns false. */
  when?(): boolean;
}

const registry = new Map<string, Command>();

/** Registering an id again replaces it, so re-running an effect or hot reload never duplicates. */
export function registerCommand(c: Command): void {
  registry.set(c.id, c);
}

export const commands = (): Command[] => [...registry.values()];

/** `$mod+Shift+KeyC|...` -> `Ctrl Shift C` for display (first binding only). */
export function formatKeys(keys: string): string {
  return keys
    .split("|")[0]
    .split("+")
    .map((k) => (k === "$mod" ? "Ctrl" : k.replace(/^(Key|Digit)/, "")))
    .join(" ");
}
