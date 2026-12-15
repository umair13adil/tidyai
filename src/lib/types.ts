// UI-side types for the screens. These mirror what the Rust core will expose
// as its commands land; until then the mock service in `service.ts` fills them.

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
  fileCount: number;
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
  oldest: string;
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
  /** A few example files, shown when the group is expanded. */
  samples: { name: string; note?: string }[];
}

export interface NameClash {
  from: string;
  to: string;
}

export interface PlanPreview {
  id: string;
  title: string;
  /** Short name of the task, for the breadcrumb. */
  label: string;
  folderName: string;
  moves: number;
  newFolders: number;
  unchanged: number;
  before: { name: string; size: string }[];
  beforeTotal: number;
  groups: PlanGroup[];
  clashes: NameClash[];
}

export interface RunResult {
  runId: string;
  moved: number;
  newFolders: number;
  skippedInUse: number;
  folderName: string;
}

export type RunStatus = "done" | "undone" | "read_only";

export interface HistoryStep {
  op: "create folder" | "move" | "rename";
  detail: string;
}

export interface HistoryRun {
  id: string;
  title: string;
  kind: SuggestionId;
  when: string;
  day: "today" | "earlier";
  folderName: string;
  summary: string;
  status: RunStatus;
  undoneOn?: string;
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
  crashReports: boolean;
  historyDays: number;
  historyBytes: number;
  version: string;
}
