import type { ReactNode } from "react";
import "./ui.css";

export const Cite = ({ onClick, children }: { onClick(): void; children: ReactNode }) => (
  <button type="button" className="cite" onClick={onClick}>
    {children}
  </button>
);
