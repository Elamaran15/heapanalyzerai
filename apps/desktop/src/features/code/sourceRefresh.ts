import type { QueryClient } from "@tanstack/react-query";
import { refreshAppPackages } from "./YourCode";

/** The source folder was connected, changed or re-read: every view built from it must refetch, the backtrace's names and code included. */
export function refreshSourceViews(qc: QueryClient) {
  for (const k of ["source-files", "annotations", "search", "frame-detail", "source-coverage"]) qc.invalidateQueries({ queryKey: [k] });
  refreshAppPackages(qc); // connected sources can change which frames are your code
}

/** Which mode the analysis is in: the dump alone, or the dump with your source. */
export const sourceStatus = (s: { java_files: number } | null) => (s ? `Source: ${s.java_files.toLocaleString("en-US")} ${s.java_files === 1 ? "file" : "files"}` : "Source: not connected");

const files = (n: number) => `${n.toLocaleString("en-US")} ${n === 1 ? "file" : "files"}`;
/** What a Refresh of the same folder found, so a refresh always answers. */
export const refreshNote = (before: number, after: number) =>
  before === after ? `Source re-read (${files(after)})` : `Source re-read: ${files(after)} (was ${before.toLocaleString("en-US")})`;
