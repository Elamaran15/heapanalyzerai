import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useSelection } from "../../state/selection";
import { inspect } from "../inspector/ObjectInspector";
import { Masked } from "../../ui/Masked";
import { useObjectPeek } from "../../ipc/queries";
import type { LineAnnotation } from "../../ipc/types";
import { Waiting } from "../../ui/Waiting";

// shortcut: a panel under the editor, not a Monaco view zone; upgrade if the peek must sit inline at the line.
export function PeekZone({ dump, annotation, onClose }: { dump: string; annotation: LineAnnotation; onClose: () => void }) {
  const { data: fields, error } = useObjectPeek(dump, annotation.object_id);
  const [why, setWhy] = useState<string | null>(null);
  const id = annotation.object_id;
  const cls = useQuery({ queryKey: ["peek-class", dump, id], queryFn: async () => (await api.objectSummary([id!]))[0]?.class_name ?? null, enabled: id != null }).data;
  const toDeclaration = async (field: string) => {
    if (!cls) return;
    const r = await api.codeAnchor(cls, field).catch(() => ({ unresolved: "could not look up the declaration" }));
    if ("anchor" in r) useSelection.getState().select({ file: r.anchor.class_name, line: r.anchor.line });
    else setWhy(`${field}: ${r.unresolved}`);
  };
  const title = visibleText(annotation.variable ?? annotation.label).text;
  return (
    <section
      aria-label={`Peek: ${title}`}
      className="border-t p-2 text-xs mono max-h-48 overflow-auto"
      style={{ borderColor: "var(--border)" }}
      onKeyDown={(e) => e.key === "Escape" && onClose()}
    >
      <div className="flex justify-between mb-1">
        <strong>{title}</strong>
        {annotation.object_id != null && (
          <button className="btn" onClick={() => inspect(annotation.object_id!)}>
            Inspect
          </button>
        )}
        <button className="btn" onClick={onClose} autoFocus>
          Close peek
        </button>
      </div>
      {fields?.map((f, i) => (
        <div key={i} className="flex gap-3">
          <button className="text-left underline decoration-dotted" disabled={!cls} onClick={() => toDeclaration(f.name)}>
            {visibleText(f.name).text}
          </button>
          <span className="muted">
            <Masked text={f.value.display} masked={f.value.masked && !f.value.preview} reasons={f.value.reasons} target={{ id: annotation.object_id!, field: f.name }} name={visibleText(f.name).text} />
            {f.value.preview && <Masked {...f.value.preview} target={{ id: annotation.object_id!, field: f.name }} name={visibleText(f.name).text} />}
          </span>
          {f.bytes != null && <span>{bytes(f.bytes).replace(".0 ", " ")}</span>}
        </div>
      )) ?? <div className="muted">{error ? "Could not load this object." : <Waiting />}</div>}
      {why && <div role="status" className="muted mt-1">{visibleText(why).text}</div>}
    </section>
  );
}
