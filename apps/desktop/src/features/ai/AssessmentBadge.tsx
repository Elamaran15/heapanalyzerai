import { useQuery } from "@tanstack/react-query";
import type { NavTarget } from "../../app/router";
import { api } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { isUnavailable } from "../../ipc/queries";
import type { AiCite, AiClaim, AiLabel, Assessment } from "../../ipc/types";
import { Claim } from "../../ui/Claim";
import { Tag } from "../../ui/Tag";
import { classOf } from "../code/classOf";
import "./ai.css";

export const LABEL_TEXT: Record<AiLabel, string> = { "likely-real": "likely real", "likely-by-design": "likely by design", "needs-more-info": "needs more info" };
const GLYPH: Record<AiLabel, string> = { "likely-real": "✔", "likely-by-design": "≈", "needs-more-info": "?" };

/** "Likely real" needs a claim the evidence states directly; otherwise it reads as "needs more info". */
export function shown(a: Pick<Assessment, "label" | "why">): { label: AiLabel; note: string | null } {
  const direct = a.why.some((c) => c.kind === "observed");
  return a.label === "likely-real" && !direct ? { label: "needs-more-info", note: "no direct evidence" } : { label: a.label, note: null };
}

// A backend without the AI commands, or no AI yet, means no assessments.
export const useAiState = (dump: string | null) =>
  useQuery({
    queryKey: ["ai-state", dump],
    queryFn: () => api.aiState().catch((e) => (isUnavailable(e) ? null : Promise.reject(e))),
    enabled: !!dump,
    retry: false,
  });

/** UI-only, per analysis: finding id → why the last AI run could not assess it. Set by the AI panel. */
export const useAiFailed = (dump: string | null) =>
  useQuery<Record<string, string>>({ queryKey: ["ai-failed", dump], queryFn: () => ({}), enabled: false, staleTime: Infinity, gcTime: Infinity });

const v = (s: string) => visibleText(s).text;

/** `compact` (findings rows): the label, provenance in the title and the accessible name. */
export function AssessmentBadge({ detector, assessment, override, failed, compact = false }: { detector: string; assessment?: Assessment; override?: AiLabel; failed?: string; compact?: boolean }) {
  if (detector === "crash-site")
    return (
      <span className="ai-badge">
        <Tag kind="fact"><span aria-hidden="true">⚑</span> Crash site — certain</Tag>
      </span>
    );
  if (!assessment) return failed ? <span className="muted" title={v(failed)}>AI could not complete this step</span> : <span className="muted">Not assessed</span>;
  const s = shown(assessment);
  const prov = `AI-generated · ${v(assessment.connection)} · ${v(assessment.model)}`;
  return (
    <span className="ai-badge" title={compact ? prov : undefined}>
      {override ? (
        <Tag kind="fact">You: {LABEL_TEXT[override]} (AI said {LABEL_TEXT[s.label]})</Tag>
      ) : (
        <Tag kind="ai"><span aria-hidden="true">{GLYPH[s.label]}</span> AI: {LABEL_TEXT[s.label]}</Tag>
      )}
      {s.note && !compact && <span className="text-sm">{s.note}</span>}
      {compact ? <span className="sr-only">, {prov}</span> : <span className="ai-prov">{prov}</span>}
    </span>
  );
}

function nav(c: AiCite): NavTarget | null {
  switch (c.kind) {
    case "object": return { object: c.id };
    case "thread": return { thread: c.serial };
    case "frame": return { thread: c.serial, frame: c.index };
    // The Code screen reads `file` as a class and opens `path` as the file.
    case "code": return { file: classOf(c.file), line: c.line, path: c.file };
    default: return null;
  }
}

/** Validated AI claims; finding/class cites have no view to open, so they are plain chips. */
export function AiClaims({ claims, go }: { claims: AiClaim[]; go: (t: NavTarget) => void }) {
  return claims.map((cl, i) => {
    const chips = cl.citations.flatMap((c) => (c.kind === "finding" ? [`finding ${c.id}`] : c.kind === "class" ? [`class ${c.name}`] : []));
    return (
      <Claim
        key={i}
        claim={{ text: cl.text, kind: cl.kind, citations: cl.citations.flatMap((c) => nav(c) ?? []) }}
        go={go}
        extra={chips.length ? chips.map((t, j) => <span key={j} className="cite ai-chip">{v(t)}</span>) : undefined}
      />
    );
  });
}

/** Why + What would change my mind. Every claim the backend validated is shown; finding/class cites are plain chips. */
export function AiWhy({ a, go }: { a: Assessment; go: (t: NavTarget) => void }) {
  return (
    <>
      <h2 className="fd-h2">Why</h2>
      <AiClaims claims={a.why} go={go} />
      {a.would_change.length > 0 && (
        <>
          <h2 className="fd-h2">What would change my mind</h2>
          <ul className="list-disc pl-6">
            {a.would_change.map((t, i) => <li key={i}>{v(t)}</li>)}
          </ul>
        </>
      )}
    </>
  );
}
