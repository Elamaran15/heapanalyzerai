// Hash routes <-> navigation targets (deep links, FR-VIEW-13). Pure, so it is unit-tested.
export interface NavTarget {
  thread?: number;
  frame?: number;
  object?: number;
  file?: string;
  line?: number;
  /** The exact source file to open (navigation hits); `file` alone goes through the class rule. */
  path?: string;
}

const UINT = /^\d+$/;

export function toHash(t: NavTarget): string {
  if (t.file) {
    // encodeURI keeps "/" readable; "#" and "?" would end the path, so escape them too.
    const f = encodeURI(t.file).replace(/#/g, "%23").replace(/\?/g, "%3F");
    return `#/code/${f}${t.line != null ? `:${t.line}` : ""}`;
  }
  if (t.object != null) return `#/object/0x${t.object.toString(16)}`;
  if (t.thread != null) return `#/threads/${t.thread}${t.frame != null ? `/frame/${t.frame}` : ""}`;
  return "#/";
}

export function parseHash(h: string): NavTarget | null {
  const m = /^#\/(threads|code|object)\/(.+)$/.exec(h);
  if (!m) return null;
  const [, kind, rest] = m;
  if (kind === "threads") {
    const p = rest.split("/");
    if (p.length === 1 && UINT.test(p[0])) return { thread: Number(p[0]) };
    if (p.length === 3 && UINT.test(p[0]) && p[1] === "frame" && UINT.test(p[2])) return { thread: Number(p[0]), frame: Number(p[2]) };
    return null;
  }
  if (kind === "object") return /^0x[0-9a-f]+$/i.test(rest) ? { object: parseInt(rest, 16) } : null;
  // The last ":digits" is the line; Windows paths may contain other colons.
  const lm = /^(.*):(\d+)$/.exec(rest);
  const path = lm ? lm[1] : rest;
  if (!path) return null;
  try {
    const file = decodeURI(path);
    return lm ? { file, line: Number(lm[2]) } : { file };
  } catch {
    return null;
  }
}
