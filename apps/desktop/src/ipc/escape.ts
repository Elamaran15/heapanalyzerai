// Heap content is untrusted: neutralise Markdown syntax and make invisible characters visible.
export function escapeMarkdown(s: string): string {
  return s.replace(/[\r\n]+/g, " ").replace(/[\\`*_{}[\]()#+\-.!|<>~&=:@]/g, "\\$&");
}

// C0/C1 controls, line/paragraph separators, bidi embeddings/overrides/isolates, zero-width, BOM, soft hyphen,
// Arabic letter mark, Mongolian vowel separator, interlinear annotations and tag characters.
const HIDDEN = /[\u0000-\u001F\u007F-\u009F\u00AD\u061C\u180E\u200B-\u200F\u2028-\u202E\u2060-\u206F\uFEFF\uFFF9-\uFFFB\u{E0000}-\u{E007F}]/gu;

export function visibleText(s: string, max = 500): { text: string; truncated: boolean } {
  const truncated = s.length > max;
  const text = (truncated ? s.slice(0, max) : s).replace(
    HIDDEN,
    (c) => "\\u" + c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0"),
  );
  return { text, truncated };
}

// Monaco hover text: make hidden characters visible first, then neutralise Markdown.
export function crashHoverMarkdown(method: string): string {
  return `**${escapeMarkdown(visibleText(method).text)}** was running here when the dump was written`;
}
