import { Fragment, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Term } from "../../ui/Term";
import { bytes, type LocalRef } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { inspect } from "../inspector/inspect";
import { Masked } from "../../ui/Masked";
import { shortType } from "../values/describe";
import { ValueTree } from "../values/ValueTree";
import { useValueSummaries } from "../values/useValueSummaries";
import type { Mode } from "../../state/prefs";

/** A local's value as the engine sent it: its text (masked if sensitive), or its type. */
/** `typeShown`: the caller already names the type beside it, so a plain object shows `{…}` instead of repeating it. */
export function LocalValue({ l, d, typeShown = false }: { l: LocalRef; d?: { text: string; masked: boolean }; typeShown?: boolean }) {
  const type = visibleText(shortType(l.class_name)).text;
  if (l.preview) return <Masked text={`"${l.preview.text}"`} masked={l.preview.masked} reasons={l.preview.reasons} target={{ id: l.object_id }} name={type} />;
  // A boxed number, enum or collection size from the shared summaries; otherwise just the type.
  if (d && d.text !== shortType(l.class_name)) return <Masked text={d.text} masked={d.masked} reasons={[]} target={{ id: l.object_id }} name={type} />;
  return typeShown ? <span className="muted" title="An object: expand it to see its fields">{"{…}"}</span> : <span className="muted">{type}</span>;
}

/** `names`: variable names from your source, one per local (null when unknown); undefined without source. */
export function LocalsTable({ locals, mode, dump = null, names }: { locals: LocalRef[]; mode: Mode; dump?: string | null; names?: (string | null)[] }) {
  const [open, setOpen] = useState<Set<number>>(new Set());
  const { described } = useValueSummaries(dump, [...new Set(locals.map((l) => l.object_id))]);
  const toggle = (id: number) =>
    setOpen((s) => {
      const n = new Set(s);
      if (!n.delete(id)) n.add(id);
      return n;
    });
  if (mode === "plain") {
    return (
      <div className="th-locals">
        <p className="muted">
          This <Term id="frame">call</Term> holds {locals.length} {locals.length === 1 ? "object" : "objects"}
          {locals.length > 0 && ":"}
        </p>
        <ul className="th-plain-values">
          {locals.slice(0, 3).map((l) => (
            <li key={l.object_id}>
              <LocalValue l={l} d={described.get(l.object_id)} />
            </li>
          ))}
        </ul>
      </div>
    );
  }
  return (
    <div className="th-locals">
      <table>
        <thead>
          <tr>
            <th scope="col"><span className="sr-only">Expand</span></th>
            <th scope="col">Value</th>
            <th scope="col">Type</th>
            <th scope="col">
              <Term id="shallow-size">Size</Term>
            </th>
            <th scope="col">
              <Term id="retained-size">Kept alive</Term>
            </th>
            <th scope="col">Actions</th>
          </tr>
        </thead>
        <tbody>
          {locals.map((l, i) => {
            const name = names?.[i] ?? null;
            const hex = `0x${l.object_id.toString(16)}`;
            const type = visibleText(shortType(l.class_name)).text;
            const isOpen = open.has(l.object_id);
            return (
              <Fragment key={l.object_id}>
                <tr title={`${visibleText(l.class_name).text} · ${hex}`}>
                  <td>
                    {dump && (
                      <button className="btn btn-ghost btn-icon" aria-expanded={isOpen} aria-label={`${isOpen ? "Collapse" : "Expand"} ${type}`} onClick={() => toggle(l.object_id)}>
                        {isOpen ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />}
                      </button>
                    )}
                  </td>
                  <td className="mono th-value">
                    {name && <span className="th-var">{name} = </span>}
                    <LocalValue l={l} d={described.get(l.object_id)} typeShown />
                  </td>
                  <td className="mono" title={visibleText(l.class_name).text}>{type}</td>
                  <td className="tabular-nums">{bytes(l.shallow_bytes)}</td>
                  <td className="tabular-nums th-kept">
                    {l.retained_bytes == null ? "—" : bytes(l.retained_bytes)}
                    {l.largest_reachable && (
                      <small className="muted">
                        {`${bytes(l.largest_reachable.bytes)} in ${visibleText(l.largest_reachable.via_field || "a child").text} (${visibleText(shortType(l.largest_reachable.class_name)).text})`}
                      </small>
                    )}
                  </td>
                  <td>
                    <button className="btn" onClick={() => inspect(l.object_id)} aria-label={`Inspect ${hex}`}>
                      Inspect
                    </button>
                  </td>
                </tr>
                {isOpen && dump && (
                  <tr className="th-local-fields">
                    <td />
                    <td colSpan={5}>
                      <ValueTree dump={dump} id={l.object_id} />
                    </td>
                  </tr>
                )}
              </Fragment>
            );
          })}
        </tbody>
      </table>
      <p className="muted">
        {names ? "Names come from your source, matched by type. " : <>A <Term id="heap-dump">heap dump</Term> stores which objects a <Term id="frame">frame</Term> holds, not the <Term id="local-variable">variable</Term> names. </>}
        Numbers and flags held directly by a method are not in heap dumps.
      </p>
    </div>
  );
}
