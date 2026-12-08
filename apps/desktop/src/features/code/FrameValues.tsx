import { useState } from "react";
import { Braces, ChevronDown, ChevronRight } from "lucide-react";
import type { FrameView } from "../../ipc/types";
import { visibleText } from "../../ipc/escape";
import { shortType } from "../values/describe";
import { ValueTree } from "../values/ValueTree";
import { useValueSummaries } from "../values/useValueSummaries";
import { LocalValue } from "../threads/LocalsTable";
import { useFrameDetail } from "../../ipc/queries";
import { bytes } from "../../ipc/api";

/** The selected frame's locals, named from your source, with their values and what each keeps alive; each one expands into its fields. */
export function FrameValues({ dump, frame, serial, index }: { dump: string; frame: FrameView | undefined; serial?: number; index?: number }) {
  const [open, setOpen] = useState<Set<number>>(new Set());
  const locals = frame?.locals_detail ?? [];
  const names = useFrameDetail(dump, serial ?? 0, index ?? 0, !!frame && serial != null && index != null).data?.names;
  const { described } = useValueSummaries(dump, [...new Set(locals.map((l) => l.object_id))]);
  return (
    <section aria-label="Values in this frame" className="pane pane-values">
      <h2 className="pane-head">
        <Braces size={14} className="pane-icon" aria-hidden="true" />
        <span className="pane-title">Values in this frame</span>
        {frame && <span className="pane-sub mono">{visibleText(shortType(frame.class_name)).text}.{visibleText(frame.method).text}</span>}
        {frame && locals.length > 0 && <span className="pane-count">{locals.length}</span>}
      </h2>
      {!frame ? (
        <p className="muted fv-note pane-body">Pick a frame in the call stack.</p>
      ) : locals.length === 0 ? (
        <p className="muted fv-note pane-body">This frame holds no objects.</p>
      ) : (
        <ul className="fv-list pane-body">
          {locals.map((l, i) => {
            const name = names?.[i] ?? null;
            const type = visibleText(shortType(l.class_name)).text;
            const isOpen = open.has(l.object_id);
            return (
              <li key={l.object_id}>
                <div className="fv-row" title={`${visibleText(l.class_name).text} · 0x${l.object_id.toString(16)}`}>
                  <button
                    className="btn btn-ghost btn-icon"
                    aria-expanded={isOpen}
                    aria-label={`${isOpen ? "Collapse" : "Expand"} ${type}`}
                    onClick={() =>
                      setOpen((s) => {
                        const n = new Set(s);
                        if (!n.delete(l.object_id)) n.add(l.object_id);
                        return n;
                      })
                    }
                  >
                    {isOpen ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />}
                  </button>
                  <span className="fv-type">{type}</span>
                  <span className="mono fv-value">
                    {name && <span className="th-var">{visibleText(name).text} = </span>}
                    <LocalValue l={l} d={described.get(l.object_id)} typeShown />
                  </span>
                  {l.retained_bytes != null && <span className="tabular-nums muted fv-kept" title="Kept alive">{bytes(l.retained_bytes)}</span>}
                </div>
                {isOpen && (
                  <div className="fv-nest">
                    <ValueTree dump={dump} id={l.object_id} />
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
