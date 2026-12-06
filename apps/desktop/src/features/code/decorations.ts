import { crashHoverMarkdown, escapeMarkdown, visibleText } from "../../ipc/escape";
import type { monaco } from "../../monaco";

export type CodeFrame = { line: number; kind: "crash" | "frame"; method?: string };

// Lines past the end of the file (stale source, wrong version) are dropped: Monaco would clamp them onto the last line.
export function decorationsFor(frames: CodeFrame[], lineCount: number): monaco.editor.IModelDeltaDecoration[] {
  return frames
    .filter((f) => f.line >= 1 && f.line <= lineCount)
    .map((f) => {
      const crash = f.kind === "crash";
      return {
        range: { startLineNumber: f.line, startColumn: 1, endLineNumber: f.line, endColumn: 1 },
        options: {
          isWholeLine: true,
          // Monaco decorations carry no aria-label; the line-number hover is the closest named text.
          lineNumberHoverMessage: { value: crash ? "Crash site" : "Stack frame" },
          className: crash ? "crash-line" : undefined,
          glyphMarginClassName: crash ? "gm-crash" : "gm-frame",
          glyphMarginHoverMessage: {
            value: crash ? crashHoverMarkdown(f.method ?? "") : `**${escapeMarkdown(visibleText(f.method ?? "").text)}** is on the stack here`,
          },
        },
      };
    });
}
