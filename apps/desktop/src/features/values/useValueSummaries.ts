import { useQueries, useQuery } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import type { FieldView, ObjectSummary } from "../../ipc/types";
import { describeValue, needsScalars } from "./describe";

/**
 * Summaries for a fixed set of objects, plus the first fields of those that need them (boxed numbers, enums,
 * collections), so each can be described as one value. Callers pass one stable set per page.
 */
export function useValueSummaries(dump: string | null, ids: number[]) {
  const sums = useQuery({ queryKey: ["vt-sums", dump, ids], queryFn: () => api.objectSummary(ids), enabled: !!dump && ids.length > 0, retry: false, staleTime: Infinity });
  const byId = new Map<number, ObjectSummary>((sums.data ?? []).map((s) => [s.id, s]));
  const wanted = (sums.data ?? []).filter((s) => !s.preview && s.kind === "instance" && needsScalars(s.class_name)).map((s) => s.id);
  const heads = useQueries({
    queries: wanted.map((rid) => ({ queryKey: ["vt-head", dump, rid], queryFn: () => api.objectFields(rid, 0, 8), retry: false, staleTime: Infinity })),
  });
  const scalarsOf = new Map<number, FieldView[] | undefined>(wanted.map((rid, i) => [rid, heads[i]?.data?.fields]));
  const described = new Map<number, { text: string; masked: boolean }>();
  for (const [id, s] of byId) described.set(id, describeValue(s, scalarsOf.get(id)));
  return { byId, scalarsOf, described };
}
