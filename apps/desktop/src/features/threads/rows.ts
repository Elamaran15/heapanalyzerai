import type { FrameView, ThreadStack } from "../../ipc/types";

export type Row =
  | { kind: "frame"; index: number; frame: FrameView; origin: FrameView["origin"]; culprit: boolean; oom: boolean; depth: 0 | 1 }
  | { kind: "fold"; key: string; label: string; count: number; allJdk: boolean; open: boolean };

export const isOom = (f: FrameView) => f.method === "<init>" && /(^|\.)OutOfMemoryError$/.test(f.class_name);

/** Tree rows for one stack: the engine's folds, collapsed unless open. Frames and folds are newest-first; "entry" flips them. */
export function buildRows(stack: ThreadStack, opts: { order: "entry" | "newest"; openFolds: Set<string> }): Row[] {
  const { frames, folds } = stack;
  // The culprit is the nearest app frame to the crash.
  const culprit = frames.findIndex((f) => f.origin === "app" && !isOom(f));
  const row = (index: number, depth: 0 | 1): Row => {
    const frame = frames[index];
    return { kind: "frame", index, frame, origin: frame.origin, culprit: depth === 0 && index === culprit, oom: isOom(frame), depth };
  };
  const foldAt = new Map(folds.map((f) => [f.start, f]));
  const groups: Row[][] = [];
  for (let i = 0; i < frames.length; ) {
    const fold = foldAt.get(i);
    if (!fold) {
      groups.push([row(i, 0)]);
      i++;
      continue;
    }
    const run = frames.slice(fold.start, fold.end + 1);
    const key = `fold:${fold.start}`;
    const open = opts.openFolds.has(key);
    const kids = open ? run.map((_, k) => row(fold.start + k, 1)) : [];
    groups.push([{ kind: "fold", key, label: fold.label, count: run.length, allJdk: run.every((f) => f.origin === "jdk"), open }, ...(opts.order === "entry" ? kids.reverse() : kids)]);
    i = fold.end + 1;
  }
  return (opts.order === "entry" ? groups.reverse() : groups).flat();
}

/** The key of the fold that hides frame `index`, or null when the frame is always shown. */
export const foldKeyOf = (stack: ThreadStack, index: number): string | null => {
  const f = stack.folds.find((x) => index >= x.start && index <= x.end);
  return f ? `fold:${f.start}` : null;
};
