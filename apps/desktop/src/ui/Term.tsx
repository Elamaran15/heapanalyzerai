import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { GLOSSARY, type TermId } from "../features/glossary/terms";
import { usePrefs } from "../state/prefs";
import "./ui.css";

const POP_W = 320;
const placeAt = (r: DOMRect) => ({ left: Math.max(8, Math.min(r.left, window.innerWidth - POP_W - 8)), top: r.bottom + 4 });

// A toggletip: opened by click, Enter or Space (never hover alone), closed by Escape, an outside click, scrolling or leaving it.
export function Term({ id, children }: { id: TermId; children: ReactNode }) {
  const mode = usePrefs((s) => s.mode);
  const [at, setAt] = useState<{ left: number; top: number } | null>(null);
  const btn = useRef<HTMLButtonElement>(null);
  const pop = useRef<HTMLSpanElement>(null);
  const popId = useId();
  const open = at != null;
  useEffect(() => {
    if (!open) return;
    const inside = (n: EventTarget | null) => btn.current?.contains(n as Node) || pop.current?.contains(n as Node);
    const away = (e: PointerEvent) => inside(e.target) || setAt(null);
    // Placed against the viewport, so a scroll moves it with its term (content loading elsewhere scrolls too);
    // once the term is off screen there is nothing to point at, so it closes.
    const follow = () => {
      const r = btn.current?.getBoundingClientRect();
      setAt(r && r.bottom > 0 && r.top < window.innerHeight ? placeAt(r) : null);
    };
    document.addEventListener("pointerdown", away);
    window.addEventListener("scroll", follow, true);
    window.addEventListener("resize", follow);
    return () => {
      document.removeEventListener("pointerdown", away);
      window.removeEventListener("scroll", follow, true);
      window.removeEventListener("resize", follow);
    };
  }, [open]);
  const toggle = () => {
    const r = btn.current?.getBoundingClientRect();
    setAt(open || !r ? null : placeAt(r));
  };
  const e = GLOSSARY[id];
  return (
    <>
      <button
        ref={btn}
        type="button"
        className="term"
        aria-expanded={open}
        aria-controls={popId}
        onClick={toggle}
        onBlur={() => setAt(null)}
        onKeyDown={(ev) => {
          if (open && ev.key === "Escape") {
            ev.stopPropagation();
            setAt(null);
          }
        }}
      >
        {children}
      </button>
      {/* Portalled so scroll boxes and transformed rows (the call tree) cannot clip or cover it. Always mounted so
          aria-controls resolves and the live region announces the text when it fills. */}
      {createPortal(
        <span
          ref={pop}
          id={popId}
          role="status"
          aria-live="polite"
          className={open ? "term-pop" : "sr-only"}
          style={at ? { left: at.left, top: at.top, maxWidth: POP_W } : undefined}
          // Keeps focus on the term, so clicking the text (to select it) does not blur and close it.
          onMouseDown={(ev) => ev.preventDefault()}
        >
          {open && (
            <>
              <strong>{e.term}</strong> <span>{e[mode]}</span>
            </>
          )}
        </span>,
        document.body,
      )}
    </>
  );
}
