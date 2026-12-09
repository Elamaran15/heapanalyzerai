import { useState, type ReactNode } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import { ChevronDown, ChevronRight, SquareArrowOutUpRight } from "lucide-react";
import { api, bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useRetainedSizes } from "../../ipc/queries";
import type { EntryPage, EntryView, FieldView, ObjectSummary } from "../../ipc/types";
import { Masked } from "../../ui/Masked";
import { inspect } from "../inspector/inspect";
import { describeValue, shortType } from "./describe";
import { useValueSummaries } from "./useValueSummaries";
import "./values.css";
import { Waiting } from "../../ui/Waiting";

const PAGE = 200; // long collections: 12,000 elements is 60 clicks, not 240
const v = (s: string) => visibleText(s).text;
const nextOffset = (total: number, shown: number, lastLen: number) => (shown < total && lastLen > 0 ? shown : undefined);

/**
 * One object's contents. A map, set or list opens as its entries (with a switch to the raw fields); anything
 * else as its fields, arrays as their elements. Any reference expands in place. Pages of 50; cycles stop at
 * "shown above". Every row shows its own size and what it keeps alive.
 */
export function ValueTree({ dump, id, ancestors = [], emptyText = "No fields." }: { dump: string; id: number; ancestors?: number[]; emptyText?: string }) {
  const [raw, setRaw] = useState(false);
  const entries = useInfiniteQuery({
    queryKey: ["vt-entries", dump, id],
    queryFn: ({ pageParam }) => api.objectEntries(id, pageParam, PAGE),
    initialPageParam: 0,
    getNextPageParam: (last: EntryPage | null, all) => (last ? nextOffset(last.total, all.reduce((n, p) => n + (p?.entries.length ?? 0), 0), last.entries.length) : undefined),
    retry: false,
    staleTime: Infinity,
  });
  if (entries.isPending) return <p className="vt-note muted"><Waiting /></p>;
  const pages = (entries.data?.pages ?? []).filter((p): p is EntryPage => !!p);
  if (pages.length === 0) return <FieldsTree dump={dump} id={id} ancestors={ancestors} emptyText={emptyText} />;
  const toggle = (
    <button className="btn btn-ghost vt-switch" aria-label={raw ? "Show contents" : "Show raw fields"} onClick={() => setRaw(!raw)}>
      {raw ? "Show contents" : "Raw fields"}
    </button>
  );
  if (raw) return <FieldsTree dump={dump} id={id} ancestors={ancestors} emptyText={emptyText} head={toggle} />;
  const count = pages.reduce((n, p) => n + p.entries.length, 0);
  const total = pages[0].total;
  return (
    <div role="table" aria-label="Contents" className="vt">
      <SizeHead extra={toggle} note={`${total.toLocaleString("en-US")} ${pages[0].kind === "map" ? "entries" : "elements"}`} />
      {pages.map((p, i) => (
        <EntryRows key={i} dump={dump} ownerId={id} page={p} seen={[...ancestors, id]} />
      ))}
      {entries.hasNextPage && (
        <button className="btn btn-ghost vt-more" aria-label="Load more entries" disabled={entries.isFetchingNextPage} onClick={() => entries.fetchNextPage()}>
          Load more ({count.toLocaleString("en-US")} of {total.toLocaleString("en-US")})
        </button>
      )}
    </div>
  );
}

function SizeHead({ extra, note }: { extra?: ReactNode; note?: string }) {
  return (
    <div className="vt-head muted">
      <span className="vt-head-note">
        {note}
        {extra}
      </span>
      <span className="vt-own">Own</span>
      <span className="vt-kept">Kept alive</span>
    </div>
  );
}

function FieldsTree({ dump, id, ancestors, emptyText, head }: { dump: string; id: number; ancestors: number[]; emptyText: string; head?: ReactNode }) {
  const fields = useInfiniteQuery({
    queryKey: ["vt-fields", dump, id],
    queryFn: ({ pageParam }) => api.objectFields(id, pageParam, PAGE),
    initialPageParam: 0,
    getNextPageParam: (last, all) => nextOffset(last.total, all.reduce((n, p) => n + p.fields.length, 0), last.fields.length),
    retry: false,
    staleTime: Infinity,
  });
  const pages = fields.data?.pages ?? [];
  const count = pages.reduce((n, p) => n + p.fields.length, 0);
  const seen = [...ancestors, id];

  if (fields.isError) return <p role="alert" className="vt-note">Could not read this object's fields.</p>;
  if (fields.isPending) return <p className="vt-note muted"><Waiting /></p>;
  if (count === 0) return <p className="vt-note muted">{head}{emptyText}</p>;
  const total = pages[0]?.total ?? count;
  return (
    <div role="table" aria-label="Fields" className="vt">
      <SizeHead extra={head} />
      {/* One summary lookup per page, so loading more never refetches or blanks the rows already shown. */}
      {pages.map((p, i) => (
        <FieldRows key={i} dump={dump} ownerId={id} rows={p.fields} offset={i * PAGE} seen={seen} />
      ))}
      {fields.hasNextPage && (
        <button className="btn btn-ghost vt-more" aria-label="Load more fields" disabled={fields.isFetchingNextPage} onClick={() => fields.fetchNextPage()}>
          Load more ({count.toLocaleString("en-US")} of {total.toLocaleString("en-US")})
        </button>
      )}
    </div>
  );
}

const refsOf = (vals: FieldView["value"][]) => [...new Set(vals.flatMap((x) => (x.kind === "ref" && x.ref != null ? [x.ref] : [])))];

/** Summaries and kept-alive sizes for one page's references. */
function usePageInfo(dump: string, refs: number[]) {
  const sums = useValueSummaries(dump, refs);
  const kept = useRetainedSizes(dump, refs);
  const keptOf = new Map((kept.data ?? []).map((r) => [r.id, r.retained_bytes]));
  return { ...sums, keptOf };
}

function FieldRows({ dump, ownerId, rows, offset, seen }: { dump: string; ownerId: number; rows: FieldView[]; offset: number; seen: number[] }) {
  const { byId, scalarsOf, keptOf } = usePageInfo(dump, refsOf(rows.map((f) => f.value)));
  return (
    <>
      {rows.map((f, i) => {
        const r = f.value.ref;
        return (
          <ValueRow
            key={`${ownerId}:${offset + i}`}
            dump={dump}
            name={v(f.name)}
            label={v(f.name)}
            type={v(shortType(f.type))}
            value={<ValueCell field={f} ownerId={ownerId} summary={r != null ? byId.get(r) : undefined} scalars={r != null ? scalarsOf.get(r) : undefined} />}
            target={r}
            summary={r != null ? byId.get(r) : undefined}
            kept={r != null ? keptOf.get(r) : undefined}
            seen={seen}
          />
        );
      })}
    </>
  );
}

const asField = (name: string, value: FieldView["value"]): FieldView => ({ name, type: "", value });

function EntryRows({ dump, ownerId, page, seen }: { dump: string; ownerId: number; page: EntryPage; seen: number[] }) {
  const vals = page.entries.flatMap((e) => (e.key ? [e.key, e.value] : [e.value]));
  const { byId, scalarsOf, keptOf } = usePageInfo(dump, refsOf(vals));
  const cell = (name: string, x: FieldView["value"]) => (
    <ValueCell field={asField(name, x)} ownerId={ownerId} summary={x.ref != null ? byId.get(x.ref) : undefined} scalars={x.ref != null ? scalarsOf.get(x.ref) : undefined} />
  );
  return (
    <>
      {page.entries.map((e: EntryView) => {
        const r = e.value.ref;
        const s = r != null ? byId.get(r) : undefined;
        return (
          <ValueRow
            key={`${ownerId}:e${e.index}`}
            dump={dump}
            name={`[${e.index}]`}
            label={e.key ? <span className="vt-key">{cell("key", e.key)} →</span> : `[${e.index}]`}
            type={s ? v(shortType(s.class_name)) : ""}
            value={cell("value", e.value)}
            target={r}
            summary={s}
            kept={r != null ? keptOf.get(r) : undefined}
            seen={seen}
          />
        );
      })}
    </>
  );
}

function ValueRow(p: { dump: string; name: string; label: ReactNode; type: string; value: ReactNode; target: number | null; summary?: ObjectSummary; kept?: number | null; seen: number[] }) {
  const [open, setOpen] = useState(false);
  const { name, target, summary, seen } = p;
  const cycle = target != null && seen.includes(target);
  const expandable = target != null && !cycle && summary?.kind !== "primitive_array";
  return (
    <>
      <div role="row" className="vt-row">
        <span role="cell" className="vt-toggle">
          {expandable && (
            <button className="btn btn-ghost btn-icon" aria-expanded={open} aria-label={`${open ? "Collapse" : "Expand"} ${name}`} onClick={() => setOpen(!open)}>
              {open ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />}
            </button>
          )}
        </span>
        <span role="cell" className="vt-name" title={name}>{p.label}</span>
        <span role="cell" className="vt-type" title={p.type}>{p.type}</span>
        <span role="cell" className="vt-value">
          {p.value}
          {cycle && <span className="muted"> shown above</span>}
          {target != null && (
            <button className="btn btn-ghost btn-icon vt-open" aria-label={`Inspect ${name}`} title="Open in inspector" onClick={() => inspect(target)}>
              <SquareArrowOutUpRight size={13} aria-hidden="true" />
            </button>
          )}
        </span>
        <span role="cell" className="vt-own tabular-nums">{summary ? bytes(summary.shallow_bytes) : ""}</span>
        <span role="cell" className="vt-kept tabular-nums">{target == null ? "" : p.kept == null ? "—" : bytes(p.kept)}</span>
      </div>
      {open && target != null && (
        <div className="vt-nest">
          <ValueTree dump={p.dump} id={target} ancestors={seen} />
        </div>
      )}
    </>
  );
}

/** A field's value: the primitive, `null`, or a summary of the referenced object. Heap text stays masked until revealed. */
export function ValueCell({ field, ownerId, summary, scalars }: { field: FieldView; ownerId: number; summary?: ObjectSummary; scalars?: FieldView[] }) {
  const name = v(field.name);
  const val = field.value;
  if (val.kind === "null") return <span className="muted">null</span>;
  if (val.kind === "primitive") return <Masked text={val.display} masked={val.masked} reasons={val.reasons} target={{ id: ownerId, field: field.name }} name={name} />;
  // The engine's preview for this field carries its own privacy verdict, so it always wins over the summary.
  if (val.preview) return <Masked text={`"${val.preview.text}"`} masked={val.preview.masked} reasons={val.preview.reasons} target={{ id: ownerId, field: field.name }} name={name} />;
  if (!summary) return <span className="muted">{v(val.display)}</span>;
  const d = describeValue(summary, scalars);
  const reasons = summary.preview?.reasons ?? val.reasons;
  return <Masked text={d.text} masked={d.masked} reasons={reasons} target={{ id: ownerId, field: field.name }} name={name} />;
}
