import { useState } from "react";
import { visibleText } from "../ipc/escape";

// An error that says what to do next. The message is engine text, so it is shown as plain text.
export function ErrorState({ title, message, onRetry, onDismiss }: { title: string; message: string; onRetry: () => void; onDismiss: () => void }) {
  const [copied, setCopied] = useState(false);
  const text = visibleText(message).text;
  const copy = () => navigator.clipboard.writeText(text).then(() => setCopied(true), () => {});
  return (
    <div className="m-4 p-3 rounded-lg text-sm" role="alert" style={{ background: "var(--danger-soft)", color: "var(--danger)" }}>
      <div className="font-semibold">{title}</div>
      <div className="mono text-xs my-2 whitespace-pre-wrap break-words">{text}</div>
      <div className="flex gap-2">
        <button className="btn btn-primary" onClick={onRetry}>Try another file</button>
        <button className="btn" onClick={copy}>{copied ? "Copied" : "Copy details"}</button>
        <button className="btn ml-auto" onClick={onDismiss} aria-label="Dismiss error">Dismiss</button>
      </div>
    </div>
  );
}
