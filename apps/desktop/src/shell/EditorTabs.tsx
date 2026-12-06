import type { KeyboardEvent } from "react";
import type { Tab } from "../state/workspace";

// The tablist holds only tabs. The close "x" is a non-interactive span inside each tab (pointer users);
// keyboard users close the focused tab with Delete or Ctrl+W.
export function EditorTabs({ tabs, active, onActivate, onClose }: { tabs: Tab[]; active: string; onActivate: (id: string) => void; onClose: (id: string) => void }) {
  function onKey(e: KeyboardEvent<HTMLDivElement>) {
    const id = (e.target as HTMLElement).closest<HTMLElement>("[role=tab]")?.dataset.tabId;
    if (id && (e.key === "Delete" || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "w"))) {
      e.preventDefault();
      onClose(id);
      return;
    }
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    const i = tabs.findIndex((t) => t.id === active);
    const next = tabs[(i + (e.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length];
    if (!next) return;
    e.preventDefault();
    onActivate(next.id);
    requestAnimationFrame(() => document.getElementById(`tab-${next.id}`)?.focus());
  }
  return (
    <div className="shell-tabs" role="tablist" aria-label="Open views" onKeyDown={onKey}>
      {tabs.map((t) => (
        <button
          key={t.id}
          id={`tab-${t.id}`}
          data-tab-id={t.id}
          role="tab"
          aria-selected={t.id === active}
          aria-controls="editor-panel"
          tabIndex={t.id === active ? 0 : -1}
          className="shell-tab"
          data-active={t.id === active}
          onClick={() => onActivate(t.id)}
          onAuxClick={(e) => e.button === 1 && onClose(t.id)}
        >
          {t.title}
          <span
            className="shell-tab-close"
            aria-hidden="true"
            title={`Close ${t.title}`}
            onClick={(e) => {
              e.stopPropagation();
              onClose(t.id);
            }}
          >
            ×
          </span>
        </button>
      ))}
    </div>
  );
}
