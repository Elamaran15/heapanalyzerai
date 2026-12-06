import { visibleText } from "../../ipc/escape";

/** Thread names are not unique (two threads can both be `main`), so every label carries the serial. */
export const threadLabel = (t: { name: string; serial: number }): string => `${visibleText(t.name).text} #${t.serial}`;
