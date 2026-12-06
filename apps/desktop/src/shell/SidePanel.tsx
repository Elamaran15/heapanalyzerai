import type { ReactNode } from "react";

export function SidePanel({ title, children }: { title: string; children: ReactNode }) {
  return (
    <aside className="shell-side" aria-label={title}>
      <h2 className="shell-side-title">{title}</h2>
      <div className="shell-side-body">{children}</div>
    </aside>
  );
}
