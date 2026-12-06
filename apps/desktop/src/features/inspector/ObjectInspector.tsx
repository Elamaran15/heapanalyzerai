import { useEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, ArrowRight, X } from "lucide-react";
import { api, bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useSelection } from "../../state/selection";
import { Masked } from "../../ui/Masked";
import { shortType } from "../values/describe";
import { ValueTree } from "../values/ValueTree";
import { closeInspector, inspect } from "./inspect";

export { inspect };

// A non-modal drawer; its back stack is the shared selection history (Back/Forward here, Alt+Left/Right anywhere).
export function ObjectInspector({ dump }: { dump: string }) {
  const id = useSelection((s) => s.object);
  const canBack = useSelection((s) => s.past.length > 0);
  const canForward = useSelection((s) => s.future.length > 0);
  const asideRef = useRef<HTMLElement>(null);
  const opener = useRef<Element | null>(null);
  // Focus moves in when the drawer opens and returns to where it came from when it closes.
  useEffect(() => {
    if (id != null) {
      opener.current ??= document.activeElement;
      asideRef.current?.focus();
    } else {
      (opener.current as HTMLElement | null)?.focus?.();
      opener.current = null;
    }
  }, [id]);

  const summary = useQuery({ queryKey: ["inspect-summary", dump, id], queryFn: async () => (await api.objectSummary([id!]))[0], enabled: id != null, retry: false, staleTime: Infinity });
  if (id == null) return null;

  const s = summary.data;
  const hex = `0x${id.toString(16)}`;
  const isArray = s?.kind === "object_array" || s?.kind === "primitive_array";
  const full = s ? visibleText(s.class_name).text : hex;
  return (
    <aside ref={asideRef} tabIndex={-1} aria-label="Object inspector" className="insp" onKeyDown={(e) => e.key === "Escape" && closeInspector()}>
      <div className="insp-head">
        <button className="btn btn-ghost btn-icon" aria-label="Back" title="Back (Alt+Left)" disabled={!canBack} onClick={() => useSelection.getState().back()}>
          <ArrowLeft size={15} aria-hidden="true" />
        </button>
        <button className="btn btn-ghost btn-icon" aria-label="Forward" title="Forward (Alt+Right)" disabled={!canForward} onClick={() => useSelection.getState().forward()}>
          <ArrowRight size={15} aria-hidden="true" />
        </button>
        <strong className="insp-title mono" title={full}>{s ? visibleText(shortType(s.class_name)).text : hex}</strong>
        <button className="btn btn-ghost btn-icon" aria-label="Close inspector" title="Close (Esc)" onClick={closeInspector}>
          <X size={15} aria-hidden="true" />
        </button>
      </div>
      <p className="muted mono insp-meta">
        {hex}
        {s && ` · ${bytes(s.shallow_bytes)} own size`}
      </p>
      {summary.error && <p role="alert">Could not load this object.</p>}
      {s?.preview && (
        <p>
          <span className="muted">Value, text from the dump (untrusted): </span>
          <span className="mono">
            <Masked key={id} {...s.preview} target={{ id }} name="value" />
          </span>
          {s.preview.truncated && <span className="muted"> (cut short)</span>}
        </p>
      )}
      {s?.first_bytes_hex && <p className="muted mono">First bytes (from the dump): {visibleText(s.first_bytes_hex).text}</p>}
      {/* Fields are always asked for; the summary only words the empty case. */}
      <ValueTree
        key={id}
        dump={dump}
        id={id}
        emptyText={s?.kind === "class" ? "No fields: this is a class." : isArray ? `No fields: array of ${(s?.length ?? 0).toLocaleString("en-US")} elements.` : undefined}
      />
    </aside>
  );
}
