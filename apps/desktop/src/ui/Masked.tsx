import { useEffect, useRef, useState } from "react";
import { api } from "../ipc/api";
import { visibleText } from "../ipc/escape";
import type { Reason } from "../ipc/types";

// Same strings as Reason::label() in crates/privacy.
export const REASON_LABEL: Record<Reason, string> = {
  field_name: "sensitive field",
  jwt: "token",
  api_key: "API key",
  private_key: "private key",
  password: "password",
  card: "card number",
  iban: "bank account",
  ssn: "social security number",
  email: "email",
  phone: "phone number",
  high_entropy: "secret",
  policy: "policy",
};

/** Heap text, hidden when classified. The revealed value lives in state only, so it re-masks on unmount. */
export function Masked({ text, masked, reasons, target, name }: { text: string; masked: boolean; reasons: Reason[]; target: { id: number; field?: string }; name: string }) {
  const [shown, setShown] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const out = useRef<HTMLSpanElement>(null);
  // The Reveal button vanishes, so keep keyboard focus (and the inspector's Escape) here.
  useEffect(() => out.current?.focus(), [shown]);
  if (!masked) return <span>{visibleText(text).text}</span>;
  if (shown != null) return <span ref={out} tabIndex={-1}>{visibleText(shown).text}</span>;
  const label = REASON_LABEL[reasons[0]] ?? "sensitive";
  return (
    <>
      <span className="masked-chip">{label} · hidden</span>{" "}
      <button
        className="btn"
        aria-label={`Reveal ${name} (${label}). This is logged.`}
        onClick={() =>
          api.revealValue(target.id, target.field).then(
            (v) => setShown(v),
            (e) => setError(String(e)),
          )
        }
      >
        Reveal
      </button>
      {error && (
        <span className="muted" role="alert">
          {" "}
          {visibleText(error).text}
        </span>
      )}
    </>
  );
}
