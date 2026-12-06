import { visibleText } from "../../ipc/escape";
import { useSelection } from "../../state/selection";
import type { NavTargetHit } from "../../ipc/types";

// shortcut: a panel under the editor like PeekZone; upgrade if results must sit in a Monaco peek.
export function NavResults({ title, hits, onClose }: { title: string; hits: NavTargetHit[]; onClose: () => void }) {
  return (
    <section
      aria-label={title}
      className="border-t p-2 text-xs mono max-h-48 overflow-auto"
      style={{ borderColor: "var(--border)" }}
      onKeyDown={(e) => e.key === "Escape" && onClose()}
    >
      <div className="flex justify-between mb-1">
        <strong>{title}</strong>
        <button className="btn" onClick={onClose}>
          Close
        </button>
      </div>
      {hits.length === 0 && <div className="muted">No results.</div>}
      {hits.map((h, i) => (
        <button
          key={i}
          className="block text-left underline decoration-dotted"
          autoFocus={i === 0}
          onClick={() => useSelection.getState().select({ file: h.class_name, line: h.line, path: h.path })}
        >
          {visibleText(`${h.label} — ${h.path}:${h.line} · ${h.confidence}`).text}
        </button>
      ))}
    </section>
  );
}
