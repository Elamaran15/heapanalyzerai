import { useEffect } from "react";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./api";
import type { HistogramPageQuery, Report, SearchScope } from "./types";

// Keys carry the opened dump's path so a second dump never sees the first one's cached data.
export const reportKey = ["report"] as const;
export const threadsKey = (dump: string | null) => ["threads", dump] as const;
export const sourceKey = (dump: string | null, className: string | null) => ["source", dump, className] as const;

// The report is produced by the open_dump command, so it is only read from the cache here.
export const useReport = () =>
  useQuery<Report | null>({ queryKey: reportKey, queryFn: () => null, enabled: false, staleTime: Infinity });
export const useThreads = (dump: string | null) =>
  useQuery({ queryKey: threadsKey(dump), queryFn: api.threadOverview, enabled: !!dump });
// Frames are fetched per thread on demand; a dump never changes, so a stack is kept for the session.
export const useThreadStack = (dump: string | null, serial: number | null) =>
  useQuery({ queryKey: ["thread-stack", dump, serial], queryFn: () => api.threadStack(serial!), enabled: !!dump && serial != null, staleTime: Infinity });
export const useSource = (dump: string | null, className: string | null) =>
  useQuery({ queryKey: sourceKey(dump, className), queryFn: () => api.readSource(className!), enabled: !!dump && !!className });

// A backend without a command rejects with "unknown command"/"not found": that means "feature unavailable", not a failure, so these do not retry.
export const isUnavailable = (e: unknown) => /unknown command|^command \S+ not found/i.test(String(e));
const optional = { retry: false, staleTime: Infinity } as const;
// Histogram pages for the Memory view, one query per page so a jump to row 900,000 fetches only the pages in view
// (useInfiniteQuery can only append sequentially, which cannot jump).
export const useHistogramPages = (dump: string | null, q: Omit<HistogramPageQuery, "offset" | "limit">, pages: number[], size: number) =>
  useQueries({
    queries: pages.map((p) => ({
      queryKey: ["histogram-page", dump, q, p, size],
      queryFn: () => api.histogramPage({ ...q, offset: p * size, limit: size }),
      enabled: !!dump,
      staleTime: Infinity,
      gcTime: 30_000, // fast scrolling touches many pages; do not keep them all
    })),
  });
export const useSearch = (dump: string | null, text: string, scopes: SearchScope[]) =>
  useQuery({ queryKey: ["search", dump, text, scopes], queryFn: () => api.search(text, scopes, 30), enabled: !!dump && !!text, ...optional });
export const useSourceFiles = (dump: string | null, hotOnly: boolean) =>
  useQuery({ queryKey: ["source-files", dump, hotOnly], queryFn: () => api.listSourceFiles(hotOnly), enabled: !!dump, ...optional });
export const useAnnotations = (dump: string | null, path: string | null) =>
  useQuery({ queryKey: ["annotations", dump, path], queryFn: () => api.sourceAnnotations(path!), enabled: !!dump && !!path, ...optional });
export const useObjectPeek = (dump: string | null, id: number | null) =>
  useQuery({
    queryKey: ["peek", dump, id],
    queryFn: async () => {
      const { fields } = await api.objectFields(id!, 0, 50);
      const refs = fields.flatMap((f) => (f.value.ref != null ? [f.value.ref] : []));
      const sizes = new Map((refs.length ? await api.objectSummary(refs) : []).map((s) => [s.id, s.shallow_bytes]));
      return fields.map((f) => ({ ...f, bytes: f.value.ref != null ? (sizes.get(f.value.ref) ?? null) : null }));
    },
    enabled: !!dump && id != null,
    ...optional,
  });

// The biggest object a frame holds in locals, or null when none is sizeable or the engine lacks the command.
// Any other failure is thrown so the story can say it could not size it, rather than silently dropping the claim.
// shortcut: sizes are shallow and anything under 1 MiB is ignored, so a big collection of small objects is not named; task 4.1 adds retained sizes.
export async function largestLocal(ids: number[]) {
  try {
    return (await api.objectSummary(ids)).reduce<{ id: number; bytes: number; array: boolean } | null>(
      (m, s) => (s.shallow_bytes >= 1 << 20 && (!m || s.shallow_bytes > m.bytes) ? { id: s.id, bytes: s.shallow_bytes, array: s.class_name.endsWith("[]") } : m),
      null,
    );
  } catch (e) {
    if (isUnavailable(e)) return null;
    throw e;
  }
}
export const useLargestLocal = (dump: string | null, ids: number[]) =>
  useQuery({ queryKey: ["largest-local", dump, ids], queryFn: () => largestLocal(ids), enabled: !!dump && ids.length > 0, ...optional });
// Stacks in chunks of up to 500 (the command's cap); each result also seeds useThreadStack's per-serial cache.
export const STACK_CHUNK = 500;
export function useThreadStackChunks(dump: string | null, serials: number[]) {
  const qc = useQueryClient();
  const chunks = Array.from({ length: Math.ceil(serials.length / STACK_CHUNK) }, (_, i) => serials.slice(i * STACK_CHUNK, (i + 1) * STACK_CHUNK));
  return useQueries({
    queries: chunks.map((c) => ({
      queryKey: ["thread-stacks", dump, c],
      queryFn: async () => {
        const got = await api.threadStacks(c);
        for (const { serial, frames, folds } of got) qc.setQueryData(["thread-stack", dump, serial], { frames, folds });
        return got;
      },
      enabled: !!dump,
      staleTime: Infinity,
      retry: false,
    })),
  });
}

// Findings and retention (sub-project C). A dump never changes, so these are kept for the session.
export const useFindings = (dump: string | null) =>
  useQuery({ queryKey: ["findings", dump], queryFn: api.findings, enabled: !!dump, ...optional });
// Thread sizes need retention, which the findings call builds; refetch threads and stacks once findings have loaded.
export function useThreadsAfterRetention(dump: string | null) {
  const qc = useQueryClient();
  const done = useFindings(dump).isSuccess;
  useEffect(() => {
    if (!done) return;
    for (const k of ["threads", "thread-stack", "thread-stacks"]) qc.invalidateQueries({ queryKey: [k, dump] });
  }, [done, dump, qc]);
}
export const useRetentionPaths = (dump: string | null, id: number | null) =>
  useQuery({ queryKey: ["retention-paths", dump, id], queryFn: () => api.retentionPaths(id!, 5), enabled: !!dump && id != null, ...optional });
// Names and code come from the connected source; connecting or refreshing it invalidates "frame-detail".
export const useFrameDetail = (dump: string | null, serial: number, frame: number, enabled = true) =>
  useQuery({ queryKey: ["frame-detail", dump, serial, frame], queryFn: () => api.frameDetail(serial, frame), enabled: !!dump && enabled, retry: false, staleTime: Infinity });

export const useRetainedSizes = (dump: string | null, ids: number[]) =>
  useQuery({ queryKey: ["retained-sizes", dump, ids], queryFn: () => api.retainedSizes(ids), enabled: !!dump && ids.length > 0, ...optional });
// One query per (parent, page) so expanding a node or loading more fetches only that page.
export const useDominatorPages = (dump: string | null, keys: { parent: number | null; page: number }[], size: number) =>
  useQueries({
    queries: keys.map(({ parent, page }) => ({
      queryKey: ["dominators", dump, parent, page, size],
      queryFn: () => api.dominators(parent, page * size, size),
      enabled: !!dump,
      ...optional,
    })),
  });
