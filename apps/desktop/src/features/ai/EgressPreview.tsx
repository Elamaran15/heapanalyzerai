import { useEffect, useId, useRef, useState } from "react";
import type { AiLevel, AiPreview } from "../../ipc/types";
import "./ai.css";

const LEVELS: [AiLevel, string][] = [
  ["summaries", "Summaries only"],
  ["redacted", "Redacted"],
  ["full", "Full values"],
];
const pl = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
export const usd = (n: number) => `$${n.toFixed(2)}`;

/** PRD §9.6: what will leave the computer, before anything does. Cancel has focus; Escape cancels. */
export function EgressPreview({ preview: p, localId, error, updating = false, onLevel, onUseLocal, onCancel, onSend }: {
  preview: AiPreview;
  /** A local connection to switch to, if one exists. */
  localId: string | null;
  error?: string | null;
  /** A new preview is on its way: nothing here may be sent. */
  updating?: boolean;
  onLevel(l: AiLevel): void;
  onUseLocal(id: string): void;
  onCancel(): void;
  onSend(remember: boolean, confirm?: string): void;
}) {
  const id = useId();
  const ref = useRef<HTMLDialogElement>(null);
  const safe = useRef<HTMLButtonElement>(null);
  const [payload, setPayload] = useState(false);
  const [remember, setRemember] = useState(false);
  const [typed, setTyped] = useState("");
  const needsName = p.level === "full" && !p.local;

  useEffect(() => {
    const d = ref.current;
    const opener = document.activeElement as HTMLElement | null;
    if (d && !d.open) d.showModal();
    safe.current?.focus();
    return () => {
      if (d?.open) d.close();
      opener?.focus?.();
    };
  }, []);

  const reasons = Object.entries(p.masked_by_reason);
  return (
    <dialog ref={ref} className="confirm egress" aria-labelledby={`${id}t`} onCancel={(e) => { e.preventDefault(); onCancel(); }}>
      <h2 id={`${id}t`}>Send data to {p.destination}?</h2>
      <dl>
        <dt>Connection</dt>
        <dd>{p.connection}</dd>
        <dt>Model</dt>
        <dd>{p.model}</dd>
      </dl>
      <label className="flex gap-2 items-center">
        <span aria-hidden="true">What to send</span>
        <select aria-label="What to send" disabled={updating} value={p.level} onChange={(e) => onLevel(e.target.value as AiLevel)}>
          {LEVELS.map(([v, t]) => <option key={v} value={v}>{t}</option>)}
        </select>
      </label>
      <ul className="list-disc pl-6 my-2">
        <li>{pl(p.findings, "finding")}</li>
        <li>{pl(p.snippets, "code snippet")} ({pl(p.snippet_lines, "line")})</li>
        <li>{pl(p.values_shown, "value")} shown</li>
        <li>
          {p.masked.toLocaleString("en-US")} masked{reasons.length > 0 && `: ${reasons.map(([r, n]) => `${r} ${n}`).join(", ")}`}
        </li>
        {p.instruction_like > 0 && <li>{p.instruction_like.toLocaleString("en-US")} instruction-like text{p.instruction_like === 1 ? "" : "s"} from the dump, sent labelled as data</li>}
      </ul>
      <p>
        Estimate: ~{p.tokens_in.toLocaleString("en-US")} tokens in / ~{p.tokens_out.toLocaleString("en-US")} out,{" "}
        {p.cost_usd != null ? `≈ ${usd(p.cost_usd)}` : (p.quota_note ?? (p.local ? "Runs on this computer" : "cost unknown"))}
      </p>
      <p>Budget: this analysis {usd(p.spent_usd)} of {usd(p.budget_usd)}</p>
      <button type="button" className="btn" aria-expanded={payload} onClick={() => setPayload(!payload)}>View evidence sent</button>
      {payload && (
        <figure className="my-2">
          <figcaption id={`${id}p`} className="text-sm">Evidence sent (the system prompt and answer schema are fixed and added to it)</figcaption>
          <pre tabIndex={0} aria-labelledby={`${id}p`}>{p.payload}</pre>
        </figure>
      )}
      <label className="flex gap-2 items-center my-2">
        <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
        Don't ask again for this dump at this level
      </label>
      {needsName && (
        <label className="flex flex-col gap-1 my-2">
          Type {p.confirm_name} to confirm
          <input value={typed} onChange={(e) => setTyped(e.target.value)} autoComplete="off" spellCheck={false} />
        </label>
      )}
      {updating && <p role="status">Updating…</p>}
      {error && <p role="alert">{error}</p>}
      <div className="flex flex-wrap gap-2 mt-2">
        <button ref={safe} type="button" className="btn" onClick={onCancel}>Cancel</button>
        {localId && (
          <span className="flex flex-col">
            <button type="button" className="btn" disabled={updating} onClick={() => onUseLocal(localId)}>Use local model instead</button>
            <span className="text-sm muted">This becomes your active connection.</span>
          </span>
        )}
        <button type="button" className="btn btn-primary" disabled={updating || (needsName && typed.trim() !== p.confirm_name)} onClick={() => onSend(remember, needsName ? typed.trim() : undefined)}>
          Send
        </button>
      </div>
    </dialog>
  );
}
