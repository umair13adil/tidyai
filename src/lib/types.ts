// Types returned by TidyAI's Rust commands (src-tauri/src/app.rs). Field names
// match the camelCase JSON that serde produces.

export interface Hardware {
  /** Short machine label, e.g. "this PC" or "your Mac". */
  machine: string;
  memoryGb: number;
  gpu: string | null;
}

export type ModelTier = "standard" | "basic";

export interface ModelInfo {
  name: string;
  quant: string;
  sizeBytes: number;
  contextTokens: number;
  backend: string;
  tier: ModelTier;
  /** The model file in use. Null until one is chosen or downloaded. */
  path: string | null;
}

/** A GGUF model file already on this computer, found by `detect_models`. */
export interface FoundModel {
  path: string;
  name: string;
  quant: string | null;
  sizeBytes: number;
  /** Which tool downloaded it, such as "llama.cpp cache" or "LM Studio". */
  source: string;
  /** True for the model TidyAI would download for this computer anyway. */
  recommended: boolean;
}

export type ModelStatus =
  | { state: "not_started" }
  | {
      state: "downloading";
      downloadedBytes: number;
      totalBytes: number;
      secondsLeft: number | null;
      paused: boolean;
    }
  | { state: "warming_up" }
  | { state: "ready" }
  | { state: "failed"; message: string }
  | { state: "low_disk"; neededBytes: number; freeBytes: number; smallerModelBytes: number };

export interface SuggestedFolder {
  id: string;
  name: string;
  path: string;
  note: string;
  suggested: boolean;
}

export interface TypeCount {
  label: string;
  count: number;
}

export interface FolderSnapshot {
  name: string;
  path: string;
  files: number;
  totalBytes: number;
  oldest: string | null;
  summary: string;
  byType: TypeCount[];
}

export type SuggestionId = "sort_by_type" | "group_by_month" | "largest_files" | "oldest_files" | "rename_screenshots";

export interface Suggestion {
  id: SuggestionId;
  title: string;
  detail: string;
  readOnly: boolean;
}

export interface PlanGroup {
  folder: string;
  count: number;
  /** Every file in the group. */
  items: PlanItem[];
}

export interface PlanItem {
  /** Which change this is, for leaving it out. Missing in read-only lists. */
  step?: number;
  name: string;
  note?: string;
  /** The name it wanted was taken, so it gets a number. */
  clash: boolean;
}

export interface PlanPreview {
  id: string;
  skill: SuggestionId;
  title: string;
  /** Came from a typed request, so the AI model chose the task. */
  fromAi: boolean;
  /** Short name of the task, for the breadcrumb. */
  label: string;
  folderName: string;
  moves: number;
  newFolders: number;
  unchanged: number;
  before: { name: string; size: string }[];
  beforeTotal: number;
  groups: PlanGroup[];
}

export interface RunResult {
  runId: string;
  moved: number;
  newFolders: number;
  skippedInUse: number;
  /** The user stopped it before it finished. */
  stopped: boolean;
  folderName: string;
}

/** What an undo did. `failed` files are still where the run put them. */
export interface UndoResult {
  restored: number;
  failed: number;
}

export type RunStatus = "running" | "done" | "undone" | "read_only";

/** One line of a run's trace: request, model choice, plan, approval, result. */
export interface TraceEntry {
  label: string;
  detail: string;
  /** Unix seconds. */
  at: number;
}

export type StepState = "pending" | "done" | "skipped" | "undone";

export interface HistoryStep {
  op: "create folder" | "move" | "rename";
  detail: string;
  state: StepState;
  error?: string;
}

/** A run as saved in TidyAI's journal on disk. */
export interface HistoryRun {
  id: string;
  title: string;
  kind: SuggestionId;
  folder: string;
  folderName: string;
  /** Unix seconds. */
  startedAt: number;
  finishedAt: number | null;
  undoneAt: number | null;
  /** What the user typed, for runs that came from Ask TidyAI. */
  request: string | null;
  status: RunStatus;
  moved: number;
  skipped: number;
  newFolders: number;
  trace: TraceEntry[];
  steps: HistoryStep[];
  totalSteps: number;
}

export interface AllowedFolder {
  name: string;
  path: string;
  blocked: boolean;
}

export interface Settings {
  folders: AllowedFolder[];
  /** 0 keeps history forever. */
  historyDays: number;
  historyBytes: number;
  version: string;
}

/** Progress of a folder report, also sent as "report-status" events. */
export type ReportStatus =
  | { state: "idle" }
  | { state: "running"; folderName: string; comparing: boolean; files: number; bytes: number }
  | { state: "ready"; folderName: string; path: string }
  | { state: "failed"; message: string };

export interface RenderedReport {
  /** The page that gets saved and shared. */
  html: string;
  /** A short version for chats and email. */
  text: string;
}

export interface LaunchInfo {
  firstRun: boolean;
  folders: AllowedFolder[];
}
