// The only module that talks to Tauri IPC (no network calls — FR-SEC-10).
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { SourceCoverage, ExportFormat, ExportPreset, ExportPreview, McpApprovalRequest, McpScope } from "./types";
import type { AppPackages, AiConfig, AiDetected, AiLabel, AiLevel, AiPreview, AiRunResult, AiState, AiTask, Connection } from "./types";
import type { EntryPage, FrameDetail, AiConnection, AnchorResult, NavTargetHit, DominatorPage, DumpCard, FieldView, FindingReport, HistogramPage, HistogramPageQuery, HistogramRow, LineAnnotation, ObjectSummary, OpenError, PrivacySettings, Progress, Report, RetainedSize, RetentionPaths, SearchHit, SearchScope, SourceFile, SourceRow, SourceSpec, SourceTreeNode, StartupRequest, ThreadOverview, ThreadStack } from "./types";

export type * from "./types";

export const api = {
  aiStatus: () => invoke<AiConnection | null>("ai_status"),
  startupRequest: () => invoke<StartupRequest>("startup_request"),
  // Today's engine sends no stages; the extra arg is ignored until the Rust command takes it.
  openDump: (path: string, onProgress: (p: Progress) => void) => invoke<Report>("open_dump", { path, onProgress: new Channel<Progress>(onProgress) }),
  histogram: (filter?: string, top?: number) => invoke<HistogramRow[]>("histogram", { filter, top }),
  histogramPage: (q: HistogramPageQuery) => invoke<HistogramPage>("histogram_page", { q }),
  threadOverview: () => invoke<ThreadOverview[]>("thread_overview"),
  threadStack: (serial: number) => invoke<ThreadStack>("thread_stack", { serial }),
  threadStacks: (serials: number[]) => invoke<(ThreadStack & { serial: number })[]>("thread_stacks", { serials }),
  setSourceRoot: (path: string) => invoke<{ root: string; java_files: number }>("set_source_root", { path }),
  readSource: (className: string) => invoke<SourceFile | null>("read_source", { className }),
  listSourceFiles: (hotOnly: boolean) => invoke<SourceTreeNode[]>("list_source_files", { q: { hot_only: hotOnly } }),
  sourceAnnotations: (path: string) => invoke<LineAnnotation[]>("source_annotations", { path }),
  search: (text: string, scopes: SearchScope[], limit: number) => invoke<SearchHit[]>("search", { q: { text, scopes, limit } }),
  objectSummary: (ids: number[]) => invoke<ObjectSummary[]>("object_summary", { ids }),
  objectFields: (id: number, offset: number, limit: number) =>
    invoke<{ fields: FieldView[]; total: number }>("object_fields", { id, offset, limit }),
  frameDetail: (serial: number, frame: number) => invoke<FrameDetail>("frame_detail", { serial, frame }),
  objectEntries: (id: number, offset: number, limit: number) => invoke<EntryPage | null>("object_entries", { id, offset, limit }),
  cancelAnalysis: () => invoke<void>("cancel_analysis"),
  cancelSourceAdd: () => invoke<void>("cancel_source_add"),
  dumpCard: () => invoke<DumpCard | null>("dump_card"),
  revealValue: (id: number, field?: string) => invoke<string>("reveal_value", { id, field: field ?? null }),
  privacyStatus: () => invoke<PrivacySettings>("privacy_status"),
  setOffline: (offline: boolean) => invoke<PrivacySettings>("set_offline", { offline }),
  deleteAnalysis: () => invoke<void>("delete_analysis"),
  appPackages: () => invoke<AppPackages>("app_packages"),
  /** An empty list means automatic; invalid package text is refused. */
  setAppPackages: (packages: string[]) => invoke<AppPackages>("set_app_packages_setting", { packages }),
  dominators: (parent: number | null, offset: number, limit: number) => invoke<DominatorPage>("dominators", { parent, offset, limit }),
  retainedSizes: (ids: number[]) => invoke<RetainedSize[]>("retained_sizes", { ids }),
  retentionPaths: (objectId: number, maxPaths: number) => invoke<RetentionPaths>("retention_paths", { objectId, maxPaths }),
  findings: () => invoke<FindingReport>("findings"),
  codeAnchor: (className: string, member?: string) => invoke<AnchorResult>("code_anchor", { className, member }),
  definition: (path: string, line: number, col: number) => invoke<NavTargetHit[]>("definition", { path, line, col }),
  references: (path: string, line: number, col: number) => invoke<NavTargetHit[]>("references", { path, line, col }),
  readSourcePath: (path: string) => invoke<SourceFile | null>("read_source_path", { path }),
  mcpDecide: (id: number, scope: McpScope | null) => invoke<void>("mcp_decide", { id, scope }),
  listSources: () => invoke<SourceRow[]>("list_sources"),
  addSource: (spec: SourceSpec, token: string | null, remember: boolean, onProgress: (p: Progress) => void) =>
    invoke<SourceRow[]>("add_source", { spec, token, remember, onProgress: new Channel<Progress>(onProgress) }),
  removeSource: (id: string) => invoke<SourceRow[]>("remove_source", { id }),
  moveSource: (id: string, up: boolean) => invoke<SourceRow[]>("move_source", { id, up }),
  forgetToken: (host: string) => invoke<void>("forget_token", { host }),
  /** Saved source folders finished loading at startup (a fast reopen can finish before they do). */
  onSourcesRestored: (cb: () => void) => listen<null>("sources-restored", () => cb()),
  onMcpApproval: (cb: (r: McpApprovalRequest) => void) => listen<McpApprovalRequest>("mcp-approval", (e) => cb(e.payload)),
  onMcpApprovalClosed: (cb: (id: number) => void) => listen<number>("mcp-approval-closed", (e) => cb(e.payload)),
  aiConnections: () => invoke<AiConfig>("ai_connections"),
  aiDetect: () => invoke<AiDetected[]>("ai_detect"),
  // The key goes straight to the OS keychain; it is never returned.
  aiSaveConnection: (conn: Connection, key?: string) => invoke<Connection>("ai_save_connection", { conn, key: key || null }),
  aiRemoveConnection: (id: string) => invoke<void>("ai_remove_connection", { id }),
  aiProbe: (id: string) => invoke<Connection>("ai_probe", { id }),
  aiSetActive: (id: string | null) => invoke<void>("ai_set_active", { id }),
  // Level first so the E1 one-argument calls stay assessments.
  aiPreview: (level: AiLevel, task: AiTask = "assess", question?: string, chips?: string[]) =>
    invoke<AiPreview>("ai_preview", { task, level, question: question ?? null, chips: chips ?? null }),
  // consent is true only when the user pressed Send in the egress dialog. onProgress gets characters received so far.
  aiRun: (previewId: string, remember: boolean, consent: boolean, confirm?: string, onProgress: (n: number) => void = () => {}) =>
    invoke<AiRunResult>("ai_run", { previewId, remember, consent, confirm: confirm ?? null, onProgress: new Channel<number>(onProgress) }),
  aiChatClear: () => invoke<AiState>("ai_chat_clear"),
  /** The saved analysis as the Markdown report, exactly as Download writes it. */
  aiAnalysisMarkdown: () => invoke<string>("ai_analysis_markdown"),
  // The native Save dialog opens in Rust; resolves to the saved file name, or null when cancelled.
  aiAnalysisSave: () => invoke<string | null>("ai_analysis_save"),
  sourceCoverage: () => invoke<SourceCoverage[]>("source_coverage"),
  aiCancel: () => invoke<void>("ai_cancel"),
  aiState: () => invoke<AiState>("ai_state"),
  aiSetBudget: (usd: number) => invoke<AiState>("ai_set_budget", { usd }),
  aiOverride: (findingId: string, label: AiLabel | null) => invoke<AiState>("ai_override", { findingId, label }),
  exportPreview: (format: ExportFormat, preset: ExportPreset) => invoke<ExportPreview>("export_preview", { format, preset }),
  // The native Save dialog opens in Rust; resolves to the saved file name, or null when cancelled.
  exportSave: (format: ExportFormat, preset: ExportPreset) => invoke<string | null>("export_save", { format, preset }),
};

export function bytes(n: number): string {
  const u = ["B", "KB", "MB", "GB", "TB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return i === 0 ? `${n} B` : `${v.toFixed(1)} ${u[i]}`;
}

export const isJdk = (c: string) => /^(java|javax|jdk|sun|com\.sun)\./.test(c);

// open_dump rejects with a JSON string {kind,title,guidance}; anything else (e.g. a worker join failure) is plain text.
export function parseOpenError(e: unknown): OpenError {
  try {
    const o = JSON.parse(String(e));
    if (typeof o?.kind === "string" && typeof o.title === "string" && typeof o.guidance === "string") return o;
  } catch {}
  return { kind: "io", title: "That did not work", guidance: String(e) };
}
