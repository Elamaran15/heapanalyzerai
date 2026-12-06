import type { ReactNode } from "react";
import "./ui.css";

// fact = read from the dump (solid), rule = a fixed rule's guess (dashed outline), ai = AI output (dashed violet).
export const Tag = ({ kind, children }: { kind: "fact" | "rule" | "ai"; children: ReactNode }) => <span className={`tag tag-${kind}`}>{children}</span>;
