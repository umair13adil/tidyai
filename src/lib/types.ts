// Types returned by TidyAI's Rust commands (src-tauri/src/app.rs). Field names
// match the camelCase JSON that serde produces.

export interface Hardware {
  /** Short machine label, e.g. "this PC" or "your Mac". */
  machine: string;
  memoryGb: number;
  cpu: string;
  cores: number;
  /** The graphics card the AI engine can use. */
  gpu: { name: string; memoryGb: number; dedicated: boolean } | null;
  /** Free space on the drive that holds the models. */
  freeBytes: number | null;
}

export interface ModelDownload {
  id: string;
  downloadedBytes: number;
  totalBytes: number;
  secondsLeft: number | null;
  paused: boolean;
  error: string | null;
}

/** A model TidyAI offers for download. */
export interface LibraryModel {
  id: string;
  name: string;
  quant: string;
  sizeBytes: number;
  summary: string;
  /** Where it is, once downloaded. */
  path: string | null;
  inUse: boolean;
  recommended: boolean;
  /** Why it may not run well on this computer. */
  warning: string | null;
  partialBytes: number;
}

export interface ModelLibrary {
  hardware: Hardware;
  recommendation: { id: string; reason: string };
  models: LibraryModel[];
  download: ModelDownload | null;
  usedBytes: number;
  useGpu: boolean;
}

/** What TidyAI learned about how the user works. */
export interface Memory {
  on: boolean;
  tasks: { label: string; folderName: string; count: number }[];
  requests: number;
}

export type ModelTier = "standard" | "basic";

export interface ModelInfo {
  name: string;
  quant: string;
  sizeBytes: number;
  contextTokens: number;
  /** What runs the model now. Null while it isn't in memory. */
  backend: "graphics card" | "processor" | null;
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
  /** Larger than TidyAI would pick for this computer. */
  heavy: boolean;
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
  /** Chosen but not in memory. The next request loads it. */
  | { state: "asleep" }
  | { state: "warming_up" }
  | { state: "ready" }
  | { state: "failed"; message: string }
  | { state: "low_disk"; neededBytes: number; freeBytes: number; smallerModel: string | null; smallerModelBytes: number };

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

/** How old the scan behind a screen is. */
export interface Scanned {
  /** Milliseconds since 1970. */
  scannedAt: number;
  /** Something was added, removed or renamed at the top of the folder since. */
  outdated: boolean;
}

export interface FolderSnapshot extends Scanned {
  name: string;
  path: string;
  /** Everything here counts the files in subfolders too. */
  files: number;
  /** Files directly in the folder. */
  loose: number;
  folders: number;
  totalBytes: number;
  oldest: string | null;
  summary: string;
  byType: TypeCount[];
  /** What was left out, and why. */
  note: string | null;
  suggestions: Suggestion[];
}

export type SuggestionId = "sort_by_type" | "sort_all_by_type" | "group_by_month" | "group_all_by_month" | "photos_by_month" | "installers_aside" | "largest_files" | "oldest_files" | "rename_screenshots" | "rename_by_content" | "find_duplicates";

export interface Suggestion {
  id: SuggestionId;
  title: string;
  detail: string;
  readOnly: boolean;
  /** The user does this often in this folder. */
  habit: boolean;
  /** One of the few to start with. These come first in a list. */
  recommended: boolean;
  /** Why the AI model picked it. */
  reason: string | null;
}

export interface Recommendations {
  /** What the AI model says about the folder. */
  overview: string | null;
  suggestions: Suggestion[];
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
  /** The user's last choice for new names that are taken. */
  skipClashes: boolean;
  /** Short name of the task, for the breadcrumb. */
  label: string;
  folderName: string;
  moves: number;
  newFolders: number;
  unchanged: number;
  before: { name: string; size: string }[];
  beforeTotal: number;
  groups: PlanGroup[];
  /** Something to know about files that are not in the plan. */
  note?: string;
  /** The style of the new names, when it can be changed. */
  naming?: NamingStyle;
}

export interface NamingStyle {
  date: "first" | "last" | "none";
  separator: "space" | "dash" | "underscore";
  lowercase: boolean;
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

/** One file of a run, before and after. */
export interface Change {
  kind: "move" | "rename" | "new";
  /** For a new file, what it was made from, if that is one file. */
  from: string | null;
  to: string;
  state: StepState;
  error: string | null;
  /** Where the file is now. Null if it isn't there anymore. */
  now: string | null;
  /** It can be shown as a small picture. */
  thumb: boolean;
}

export interface RunChanges {
  folder: string;
  undone: boolean;
  /** The first changes. New folders are left out. */
  changes: Change[];
  total: number;
  /** Folders the run left empty, which are in “_tidyAI_backup” now. */
  foldersAside: number;
}

/** A run as saved in TidyAI's journal on disk. */
export interface HistoryRun {
  id: string;
  title: string;
  kind: SuggestionId | "pictures" | "videos";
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
  lastFolder: string | null;
}
