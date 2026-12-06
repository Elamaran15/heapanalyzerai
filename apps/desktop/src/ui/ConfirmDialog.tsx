import { useEffect, useId, useRef } from "react";

/** A modal `<dialog>`: the safe button gets focus first, Escape cancels, focus returns to whatever opened it. */
export function ConfirmDialog({ open, title, body, confirm, cancel, onConfirm, onCancel, error }: { open: boolean; title: string; body: string; confirm: string; cancel: string; onConfirm: () => void; onCancel: () => void; error?: string | null }) {
  const id = useId();
  const ref = useRef<HTMLDialogElement>(null);
  const safe = useRef<HTMLButtonElement>(null);
  const opener = useRef<Element | null>(null);
  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (open && !d.open) {
      opener.current = document.activeElement;
      d.showModal();
      safe.current?.focus();
    } else if (!open && d.open) {
      d.close();
      (opener.current as HTMLElement | null)?.focus?.();
    }
  }, [open]);
  return (
    <dialog
      ref={ref}
      className="confirm"
      aria-labelledby={`${id}t`}
      aria-describedby={`${id}b`}
      onCancel={(e) => {
        e.preventDefault();
        onCancel();
      }}
    >
      <h2 id={`${id}t`}>{title}</h2>
      <p id={`${id}b`}>{body}</p>
      {error && <p role="alert">{error}</p>}
      <div className="flex gap-2">
        <button ref={safe} className="btn" onClick={onCancel}>
          {cancel}
        </button>
        <button className="btn btn-primary" onClick={onConfirm}>
          {confirm}
        </button>
      </div>
    </dialog>
  );
}
