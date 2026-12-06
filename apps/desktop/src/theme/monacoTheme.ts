import { monaco } from "../monaco";

// Colours mirror tokens.css (§4.1); Monaco cannot read CSS variables.
export const DEFS = {
  dark: { base: "vs-dark", bg: "#211e1a", fg: "#efe6d6", dim: "#b8ae9f", sel: "#36412a", line: "#3a342d", you: "#93cf86", fw: "#aeb9cc", heat: "#e6b562", crash: "#f28b7d", ai: "#c2b0f2" },
  light: { base: "vs", bg: "#f4ebe0", fg: "#1d1b18", dim: "#635d55", sel: "#e2ebcf", line: "#ddd3c5", you: "#275f29", fw: "#3f4b5e", heat: "#835006", crash: "#ad3428", ai: "#5a43a6" },
} as const;

let defined = false;

function defineThemes(): void {
  if (defined) return;
  defined = true;
  for (const name of ["dark", "light"] as const) {
    const d = DEFS[name];
    const hex = (c: string) => c.slice(1);
    monaco.editor.defineTheme(`heapai-${name}`, {
      base: d.base,
      inherit: true,
      rules: [
        { token: "comment", foreground: hex(d.dim), fontStyle: "italic" },
        { token: "keyword", foreground: hex(d.you) },
        { token: "type", foreground: hex(d.fw) },
        { token: "string", foreground: hex(d.heat) },
        { token: "number", foreground: hex(d.heat) },
        { token: "annotation", foreground: hex(d.ai) },
      ],
      colors: {
        "editor.background": d.bg,
        "editor.foreground": d.fg,
        "editor.lineHighlightBackground": d.sel,
        "editor.selectionBackground": d.sel,
        "editorLineNumber.foreground": d.dim,
        "editorLineNumber.activeForeground": d.fg,
        "editorGutter.background": d.bg,
        "editorIndentGuide.background1": d.line,
        "editorCursor.foreground": d.you,
        "editorError.foreground": d.crash,
      },
    });
  }
}

export function applyMonacoTheme(theme: "dark" | "light"): void {
  defineThemes();
  monaco.editor.setTheme(`heapai-${theme}`);
}
