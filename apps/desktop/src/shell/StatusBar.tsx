import { OfflineBadge } from "../ui/OfflineBadge";

export interface StatusItem {
  key: string;
  text: string;
}

export function StatusBar({ items }: { items: StatusItem[] }) {
  return (
    <footer className="shell-status">
      {items.map((i) => (
        <span key={i.key}>{i.text}</span>
      ))}
      <OfflineBadge />
      <span className="ml-auto">Nothing has left this computer</span>
    </footer>
  );
}
