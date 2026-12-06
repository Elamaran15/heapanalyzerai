import { visibleText } from "../../ipc/escape";
import type { LocalRef } from "../../ipc/types";
import { shortType } from "../values/describe";

const SHOWN = 4;
const cut = (s: string) => (s.length > 24 ? `${s.slice(0, 23)}…` : s);

/**
 * End-of-line text for a frame's source line: what the frame holds. `described` adds summarised values
 * (a boxed number, a collection size) when known. Masked text never appears here.
 */
export function frameHint(locals: LocalRef[], described?: Map<number, { text: string; masked: boolean }>): string {
  if (locals.length === 0) return "";
  const items = locals.slice(0, SHOWN).map((l) => {
    const type = visibleText(shortType(l.class_name)).text;
    if (l.preview) return l.preview.masked ? type : `${type} = "${visibleText(cut(l.preview.text)).text}"`;
    const d = described?.get(l.object_id);
    if (!d || d.masked || d.text === shortType(l.class_name)) return type;
    const text = visibleText(cut(d.text)).text;
    // A size like ArrayList[5] already names the type.
    return text.startsWith(type) ? text : `${type} = ${text}`;
  });
  const more = locals.length > SHOWN ? ` +${locals.length - SHOWN} more` : "";
  return `holds ${items.join(", ")}${more}`;
}
