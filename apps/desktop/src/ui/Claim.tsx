import { useEffect, type ReactNode } from "react";
import Markdown from "react-markdown";
import type { NavTarget } from "../app/router";
import { Cite } from "./Cite";
import { Tag } from "./Tag";

export type ClaimData = { text: string; kind: "observed" | "inferred"; citations: NavTarget[] };

function label(t: NavTarget): string {
  if (t.file) return `${t.path ?? t.file}${t.line ? `:${t.line}` : ""}`;
  if (t.object != null) return `0x${t.object.toString(16)}`;
  if (t.thread != null) return `thread ${t.thread}${t.frame != null ? ` frame ${t.frame}` : ""}`;
  return "source";
}

// AI text is untrusted: no raw HTML, and links and images are dropped (their text stays).
// `extra` holds citations with no view to open (finding, class); they count as citations.
export function Claim({ claim, go, extra }: { claim: ClaimData; go: (t: NavTarget) => void; extra?: ReactNode }) {
  const cites = claim.citations.filter((t) => t.file || t.object != null || t.thread != null);
  const rejected = cites.length === 0 && !extra;
  // Log the length only (the text is untrusted), once per claim text.
  useEffect(() => {
    if (rejected) console.error(`Claim rejected: an AI claim needs at least one citation with a target (${claim.text.length} characters)`);
  }, [rejected, claim.text.length]);
  if (rejected) return null;
  return (
    <div className="claim">
      <Tag kind={claim.kind === "observed" ? "fact" : "ai"}>{claim.kind === "observed" ? "Observed" : "Inferred"}</Tag>
      <Markdown skipHtml disallowedElements={["a", "img"]} unwrapDisallowed>
        {claim.text}
      </Markdown>
      {cites.map((t, i) => (
        <Cite key={i} onClick={() => go(t)}>
          {label(t)}
        </Cite>
      ))}
      {extra}
    </div>
  );
}
