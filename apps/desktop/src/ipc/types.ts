// Shapes returned by the Tauri IPC commands (mirror the Rust serde types).
export interface SizeModel {
  name: string;
  header: number;
  array_header: number;
  ref_size: number;
  align: number;
}

export interface Summary {
  path: string;
  file_bytes: number;
  format: string;
  id_size: number;
  captured_at_ms: number;
  size_model: SizeModel;
  objects: number;
  instances: number;
  object_arrays: number;
  primitive_arrays: number;
  classes: number;
  gc_roots: number;
  threads: number;
  shallow_bytes: number;
  android: boolean;
  truncated: boolean;
  warnings: string[];
  index_ms: number;
}

export interface Frame {
  class_name: string;
  method: string;
  source_file: string | null;
  line: number | null;
  native: boolean;
  locals: number[];
}

export interface CrashSite {
  thread: string;
  /** Thread names repeat in pools; match on this. */
  thread_serial: number;
  certainty: "certain" | "likely";
  reason: string;
  frame_index: number;
  frames: Frame[];
}

export interface HistogramRow {
  class_name: string;
  objects: number;
  shallow_bytes: number;
}

export interface HistogramPageQuery {
  filter?: string;
  sort: { by: "shallow" | "objects" | "name"; desc: boolean };
  rollup: "class" | "package";
  offset: number;
  /** At most 1000. */
  limit: number;
}

export interface HistogramPage {
  rows: HistogramRow[];
  total_rows: number;
  /** Shallow bytes of every row matching the filter, not just this page. */
  total_bytes: number;
}

export interface Report {
  summary: Summary;
  crash_site: CrashSite | null;
  top_classes: HistogramRow[];
}

export interface ThreadInfo {
  serial: number;
  name: string;
  object_id: number;
  frames: Frame[];
}

export type ThreadState = "runnable" | "blocked" | "waiting" | "timed_waiting" | "sleeping" | "parked" | "new" | "terminated";
export type ActivityKind =
  | "crashed" | "allocating" | "waiting_db" | "waiting_network" | "idle_pool" | "waiting_lock"
  | "blocked" | "sleeping" | "running" | "jvm" | "unknown";
export type Origin = "app" | "lib" | "jdk";

export interface Activity {
  kind: ActivityKind;
  rule_id: string;
  frame_index: number | null;
}

/** One row per thread, no frames (`thread_overview`). */
export interface ThreadOverview {
  serial: number;
  name: string;
  object_id: number;
  state: ThreadState | null;
  daemon: boolean | null;
  pool_key: string;
  stack_hash: string;
  activity: Activity;
  summary: string;
  plain_summary: string;
  frame_count: number;
  app_frame_count: number;
  locals_count: number;
  first_app_frame: number | null;
  is_crash: boolean;
  /** One cell per frame, newest first. */
  strip: (Origin | "oom")[];
  /** What the thread keeps alive, its stack locals included; null until retention is built. */
  retained_bytes: number | null;
  waiting_on: Wait | null;
  /** Threads waiting on a lock or task this thread holds. */
  waiters: number;
  deadlocked: boolean;
}

export type WaitKind = "lock" | "future" | "condition" | "other";
/** What a parked thread waits on (`Thread.parkBlocker`); class names are heap text. */
export interface Wait {
  kind: WaitKind;
  blocker_id: number;
  blocker_class: string;
  lock_name: string;
  owner_serial: number | null;
  owner_object: number | null;
}

export interface LocalRef {
  object_id: number;
  class_name: string;
  shallow_bytes: number;
  retained_bytes: number | null;
  largest_reachable: { via_field: string; class_name: string; bytes: number; length: number | null } | null;
  preview: ValuePreview | null;
}

export interface FrameView extends Frame {
  origin: Origin;
  locals_detail: LocalRef[];
  /** What this frame's locals keep alive together; null until retention is built. */
  retained_bytes: number | null;
}

/** Inclusive frame indices, newest first. */
export interface Fold {
  start: number;
  end: number;
  label: string;
}

export interface ThreadStack {
  frames: FrameView[];
  folds: Fold[];
}

export interface SourceFile {
  path: string;
  text: string;
  anchor: CodeAnchor;
}

export interface StartupRequest {
  dump: string | null;
  sources: string | null;
}

/** `file` is a dotted class name (`com.acme.Foo`), not a path: the same key `read_source` and the `#/code/` route use. */
export type NavTarget = { thread: number; frame?: number } | { file: string; line?: number } | { class_name: string } | { object: number };

export interface SearchHit {
  kind: string;
  label: string;
  detail: string;
  target: NavTarget;
  score: number;
}

export type SearchScope = "thread" | "frame" | "class" | "file" | "symbol";

export interface SourceTreeNode {
  path: string;
  dir: boolean;
  bytes_held: number | null;
  thread_count: number;
}

export interface LineAnnotation {
  line: number;
  kind: "crash" | "frame" | "local" | "allocation" | "field";
  threads: number[];
  bytes: number | null;
  label: string;
  confidence: "exact" | "by_type" | "heuristic";
  object_id: number | null;
  variable: string | null;
}

export interface ValuePreview {
  text: string;
  truncated: boolean;
  masked: boolean;
  reasons: Reason[];
  untrusted: true;
}

export interface ObjectSummary {
  id: number;
  class_name: string;
  kind: "instance" | "object_array" | "primitive_array" | "class";
  shallow_bytes: number;
  length: number | null;
  preview: ValuePreview | null;
  first_bytes_hex: string | null;
}

export interface CodeSnippet {
  path: string;
  first_line: number;
  lines: string[];
  /** The line this frame stopped on. */
  at: number;
  /** The file changed after the dump was written, so lines may have moved. */
  stale: boolean;
}

/** A frame joined with your source (`frame_detail`). `names` lines up with `FrameView.locals_detail`. */
export interface FrameDetail {
  names: (string | null)[];
  is_static: boolean | null;
  code: CodeSnippet | null;
  no_source: string | null;
}

export interface EntryView {
  index: number;
  /** Map entries only. */
  key: FieldView["value"] | null;
  value: FieldView["value"];
}

/** A page of a map, set or list's contents (`object_entries`); null from the API when the object is not one. */
export interface EntryPage {
  kind: "map" | "set" | "list";
  total: number;
  entries: EntryView[];
}

export interface FieldView {
  name: string;
  type: string;
  value: { kind: "null" | "ref" | "primitive"; display: string; ref: number | null; masked: boolean; reasons: Reason[]; preview: ValuePreview | null };
}

export type AiConnection = Connection;

/** Engine progress while a dump opens (binding §11 item 7). */
export interface Progress {
  stage: "checking" | "extracting" | "hashing" | "reading" | "indexing" | "threads" | "sizes" | "retention" | "detectors" | "background" | "background_failed" | "done";
  done: number;
  total: number;
  early_signal?: { kind: "crash_site" | "biggest_class"; text: string };
}

/** Mirrors heap_ingest::DumpCard / RamVerdict. */
export type RamVerdict = { verdict: "fits"; need: number } | { verdict: "tight"; need: number; available: number };
export interface DumpCard {
  file_name: string;
  file_size: number;
  compressed_size: number | null;
  format: string;
  id_size: number;
  captured_at_ms: number;
  sha256: string | null;
  pid: number | null;
  jvm_version: string | null;
  main_class: string | null;
  ram: RamVerdict;
  warnings: string[];
}

/** Error from open_dump: kind is unsupported, not_hprof, too_big, disk, bomb, archive, cancelled or io. */
export interface OpenError {
  kind: string;
  title: string;
  guidance: string;
}
export type Reason = "field_name" | "jwt" | "api_key" | "private_key" | "password" | "card" | "iban" | "ssn" | "email" | "phone" | "high_entropy" | "policy";
export interface PrivacySettings { offline: boolean; purge_days: number; mask_all: boolean }
export interface DominatorRow { id: number; class_name: string; kind: ObjectSummary["kind"]; shallow_bytes: number; retained_bytes: number; child_count: number }
export interface DominatorPage { rows: DominatorRow[]; total: number }
export interface RetainedSize { id: number; retained_bytes: number | null }
export interface PathHop { object: number; class_name: string; field: string | null; root_kind: string | null }
export interface RetentionPaths { paths: PathHop[][]; weak_only: boolean; truncated: boolean }

// Detectors (sub-project B). Titles hold class/field/method names and sizes, never heap string values,
// but those names come from the dump too: label them untrusted when passing them to AI/MCP.
export type Severity = "critical" | "high" | "medium" | "low";
/** How sure the engine is that the finding names what holds the memory. */
export type FindingConfidence = "high" | "medium" | "low";
/** One step of a GC-root route; `field` is the slot in the previous hop that points here. */
export interface RouteHop { class_name: string; field: string | null; root_kind: string | null }
export type Citation =
  | { kind: "object"; id: number; class_name: string; retained_bytes: number | null }
  | { kind: "class"; class_name: string; instances: number; retained_bytes: number | null }
  | { kind: "field"; class_name: string; field: string; is_static: boolean }
  | { kind: "thread"; thread_serial: number }
  | { kind: "frame"; thread_serial: number; frame_index: number; class_name: string; method: string; line: number | null }
  | { kind: "count"; label: string; value: number }
  | { kind: "route"; hops: RouteHop[]; matched: number; sampled: number };
export interface FixGuidance { summary: string; steps: string[]; before: string; after: string }
export interface Finding {
  id: string;
  detector: string;
  severity: Severity;
  title_plain: string;
  title_expert: string;
  evidence: Citation[];
  retained_bytes: number;
  fix: FixGuidance;
  confidence: FindingConfidence;
  confidence_why: string;
}
export interface DetectorRun { detector: string; status: "ok" | "failed" | "timed_out"; ms: number; message: string | null }
export interface FindingReport { findings: Finding[]; runs: DetectorRun[] }

export type Confidence = "exact" | "likely" | "possible";
export interface CodeAnchor {
  path: string;
  line: number;
  confidence: Confidence;
  source: "repo";
  class_name: string;
}
export type AnchorResult = { anchor: CodeAnchor } | { unresolved: string };
// Not `NavTarget`: that name is the router's selection type.
export interface NavTargetHit {
  path: string;
  line: number;
  confidence: Confidence;
  label: string;
  class_name: string;
}
export type McpScope = "summaries" | "redacted";
/** An agent's MCP session asking for approval; `client` is self-declared and can be spoofed. */
export interface McpApprovalRequest { id: number; client: string; client_version: string; pid: number }
export interface SourceRow { id: string; kind: "folder" | "git" | "archive"; label: string; files: number; skipped: number }
export type Rev = { branch: string } | { tag: string } | { commit: string };
export type SourceSpec = { kind: "folder"; path: string } | { kind: "git"; url: string; rev: Rev } | { kind: "archive"; path: string };

// AI connections (sub-project E). Mirror the Rust serde shapes in ai-core and src-tauri/src/ai.rs exactly.
export type AiKind = "anthropic" | "open_ai" | "claude_code" | "codex";
export type AiTier = "full" | "single_shot" | "chat_only";
export type AiLevel = "summaries" | "redacted" | "full";
export type AiLabel = "likely-real" | "likely-by-design" | "needs-more-info";
export interface Connection {
  id: string;
  label: string;
  kind: AiKind;
  base_url: string;
  models: { assessment: string; chat: string; summary: string };
  /** USD per million tokens. */
  price: { input: number; output: number } | null;
  tier: AiTier | null;
  probe_note: string | null;
}
export interface AiConfig { active: string | null; connections: Connection[] }
/** Which packages count as your code, and where that list came from. */
export interface AppPackages { packages: string[]; source: "setting" | "sources" | "guessed" }
export interface AiDetected { kind: AiKind; path: string }
export interface AiPreview {
  id: string;
  kind: AiKind;
  destination: string;
  confirm_name: string;
  local: boolean;
  /** The connection's label. */
  connection: string;
  model: string;
  level: AiLevel;
  findings: number;
  snippets: number;
  snippet_lines: number;
  values_shown: number;
  masked: number;
  masked_by_reason: Record<string, number>;
  instruction_like: number;
  tokens_in: number;
  tokens_out: number;
  cost_usd: number | null;
  quota_note: string | null;
  budget_usd: number;
  spent_usd: number;
  needs_consent: boolean;
  payload: string;
}
export type AiCite =
  | { kind: "finding"; id: string }
  | { kind: "object"; id: number }
  | { kind: "class"; name: string }
  | { kind: "thread"; serial: number }
  | { kind: "frame"; serial: number; index: number }
  | { kind: "code"; file: string; line: number };
export interface AiClaim { text: string; kind: "observed" | "inferred"; citations: AiCite[] }
export interface Assessment {
  finding_id: string;
  label: AiLabel;
  why: AiClaim[];
  would_change: string[];
  connection: string;
  model: string;
  at: string;
  /** Playbook version the answer was made under; absent on answers saved before it existed. */
  playbook?: string;
}
/** The only shapes an AI may suggest; the engine checks each against the dump. */
export type AiSuggestionKind =
  | { kind: "suspect_object"; object_id: number }
  | { kind: "suspect_class"; class: string }
  | { kind: "growing_collection"; object_id: number }
  | { kind: "held_by_frame"; thread: number; frame: number; object_id: number };
/** A suggestion the engine confirmed: every figure here is the engine's. */
export interface AiSuggestion {
  confirmed: { suggestion: AiSuggestionKind; class_name: string; retained_bytes: number; instances: number | null; elements: number | null };
  why: AiClaim[];
  connection: string;
  model: string;
  playbook: string;
  at: string;
}
export interface AiRejected { suggestion: AiSuggestionKind; reason: string }
export interface AiRunResult {
  assessments: Assessment[];
  /** [finding_id, reason] */
  failed: [string, string][];
  spent_usd: number;
  budget_usd: number;
  /** e.g. the results could not be saved. */
  warning: string | null;
  chat: AiChatTurn | null;
  story: AiStory | null;
  /** Older backends omit it. */
  analysis?: AiAnalysis | null;
  /** Why a chat or story run produced nothing. */
  failed_reason: string | null;
  suggestions: AiSuggestion[];
  /** What the run used; cost only when the price is known. Older backends omit them. */
  tokens_in?: number;
  tokens_out?: number;
  cost_usd?: number | null;
  rejected: AiRejected[];
}
export interface AiState {
  spent_usd: number;
  budget_usd: number;
  consents: { connection_id: string; model: string; level: AiLevel; destination: string }[];
  assessments: Record<string, Assessment>;
  overrides: Record<string, AiLabel>;
  chat: AiChatTurn[];
  story: AiStory | null;
  /** Older backends omit these. */
  analysis?: AiAnalysis | null;
  suggestions?: AiSuggestion[];
  rejected?: AiRejected[];
}
export type AiTask = "assess" | "chat" | "story" | "analysis";
export type AiIssueSeverity = "critical" | "high" | "medium" | "low";
/** One issue of the full analysis; every list is engine-checked claims. */
export interface AiIssue {
  title: string;
  finding_id: string | null;
  severity: AiIssueSeverity;
  where: AiClaim[];
  why: AiClaim[];
  flow: AiClaim[];
  fix: AiClaim[];
}
export interface AiAnalysis { summary: AiClaim[]; issues: AiIssue[]; connection: string; model: string; at: string; playbook: string; tokens_in?: number; tokens_out?: number }
/** A class of your code on the stacks: the file that holds it, or why none does. */
export interface SourceCoverage { class: string; path: string | null; reason: string | null }
export interface AiChatTurn { question: string; claims: AiClaim[]; connection: string; model: string; at: string }
export interface AiStory { claims: AiClaim[]; connection: string; model: string; at: string }
export type ExportFormat = "html" | "github" | "ado" | "linear" | "jira" | "csv";
export type ExportPreset = "internal" | "customer_safe" | "executive";
/** The exact text a Save would write, with what redaction masked in it. */
export interface ExportPreview { text: string; masked_count: number; reasons: Reason[] }
