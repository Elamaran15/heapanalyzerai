import { BookOpenText, CodeXml, Flag, ListTree, MemoryStick, PanelLeftClose, PanelLeftOpen, Sparkles, type LucideIcon } from "lucide-react";

export type ActivityId = "story" | "threads" | "code" | "memory" | "ai" | "findings";

const ITEMS: { id: ActivityId; label: string; Icon: LucideIcon }[] = [
  { id: "story", label: "Incident story", Icon: BookOpenText },
  { id: "threads", label: "Threads", Icon: ListTree },
  { id: "code", label: "Code", Icon: CodeXml },
  { id: "memory", label: "Memory", Icon: MemoryStick },
  { id: "findings", label: "Findings", Icon: Flag },
  { id: "ai", label: "AI assistant", Icon: Sparkles },
];

export function ActivityBar({
  current,
  onPick,
  crashed,
  sideOpen,
  onToggleSide,
}: {
  current: ActivityId | null;
  onPick: (id: ActivityId) => void;
  crashed?: number;
  sideOpen?: boolean;
  onToggleSide?: () => void;
}) {
  const SideIcon = sideOpen ? PanelLeftClose : PanelLeftOpen;
  return (
    <nav className="shell-activity" aria-label="Views">
      {ITEMS.map(({ id, label, Icon }) => (
        <button
          key={id}
          className="shell-activity-btn"
          aria-current={current === id ? "page" : undefined}
          aria-label={label}
          title={label}
          onClick={() => onPick(id)}
        >
          <Icon size={20} strokeWidth={1.6} aria-hidden="true" />
          {id === "threads" && !!crashed && (
            <span className="shell-badge" aria-label={`${crashed} crashed thread${crashed > 1 ? "s" : ""}`}>
              {crashed}
            </span>
          )}
        </button>
      ))}
      {onToggleSide && (
        // The side panel can be dragged shut; this is the visible way back (Ctrl+B does the same).
        <button
          className="shell-activity-btn shell-activity-end"
          aria-pressed={sideOpen}
          aria-label={sideOpen ? "Hide side panel" : "Show side panel"}
          title={`${sideOpen ? "Hide" : "Show"} side panel (Ctrl+B)`}
          onClick={onToggleSide}
        >
          <SideIcon size={20} strokeWidth={1.6} aria-hidden="true" />
        </button>
      )}
    </nav>
  );
}
