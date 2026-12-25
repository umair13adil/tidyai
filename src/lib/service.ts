// The UI talks to TidyAI's Rust core only through this file. Every method is an
// `invoke()` of a command in src-tauri/src/app.rs; model status also arrives as
// a "model-status" event while it downloads or starts.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import type {
  FolderSnapshot,
  FoundModel,
  Hardware,
  HistoryRun,
  LaunchInfo,
  Memory,
  ModelDownload,
  ModelInfo,
  ModelLibrary,
  ModelStatus,
  NamingStyle,
  PlanPreview,
  Recommendations,
  RenderedReport,
  ReportStatus,
  RunChanges,
  RunResult,
  Scanned,
  Settings,
  SuggestedFolder,
  Suggestion,
  SuggestionId,
  UndoResult,
} from "./types";

export const tidy = {
  launchInfo: () => invoke<LaunchInfo>("launch_info"),
  getHardware: () => invoke<Hardware>("get_hardware"),
  getModel: () => invoke<ModelInfo>("get_model"),
  modelStatus: () => invoke<ModelStatus>("model_status"),

  /** Model files on this computer, best first. Looks in the folders of other AI apps, and with `everywhere` on the drives too. */
  detectModels: (everywhere = false) => invoke<FoundModel[]>("detect_models", { everywhere }),
  /** Starts using a model that is already here, if none is in use. */
  autoSelectModel: () => invoke<void>("auto_select_model"),
  useModel: (path: string) => invoke<void>("use_model", { path }),
  /** Downloads a model from the library, or the recommended one. */
  startModelDownload: (id?: string, switchWhenDone = false) => invoke<void>("start_model_download", { id: id ?? null, switch: switchWhenDone }),
  pauseModelDownload: (paused: boolean) => invoke<void>("pause_model_download", { paused }),
  modelLibrary: () => invoke<ModelLibrary>("model_library"),
  removeModel: (id: string) => invoke<void>("remove_model", { id }),
  /** Starts loading the model, so a request typed next gets a faster answer. */
  wakeModel: () => invoke<void>("wake_model"),
  setUseGpu: (on: boolean) => invoke<void>("set_use_gpu", { on }),
  onDownload: (fn: (d: ModelDownload | null) => void) => listen<ModelDownload | null>("model-download", (e) => fn(e.payload)),

  recentRequests: (path: string) => invoke<string[]>("recent_requests", { path }),
  memory: () => invoke<Memory>("get_memory"),
  setMemoryOn: (on: boolean) => invoke<Memory>("set_memory_on", { on }),
  clearMemory: () => invoke<Memory>("clear_memory"),

  suggestedFolders: () => invoke<SuggestedFolder[]>("suggested_folders"),
  addFolder: (path: string) => invoke<void>("add_folder", { path }),
  /** The folder TidyAI was opened with, for example from File Explorer. */
  takeOpenedFolder: () => invoke<string | null>("take_opened_folder"),
  /** Fires when a folder is opened with TidyAI while it is already running. */
  onFolderOpened: (fn: () => void) => listen("folder-opened", () => fn()),
  onDragDrop: (fn: (e: { over: boolean; paths: string[] }) => void) =>
    getCurrentWebview().onDragDropEvent(({ payload }) =>
      fn({ over: payload.type === "enter" || payload.type === "over", paths: payload.type === "drop" ? payload.paths : [] }),
    ),
  /** Looks through the folder and all its subfolders. A large folder comes from the last scan, if there is one. */
  scanFolder: (path: string) => invoke<FolderSnapshot>("scan_folder", { path }),
  /** Forgets the last scan, so listing the folder next looks through it again. */
  rescanFolder: (path: string) => invoke<void>("rescan_folder", { path }),
  /** The number of files found so far, while a folder is scanned. */
  onScanProgress: (fn: (files: number) => void) => listen<number>("scan-progress", (e) => fn(e.payload)),
  suggestions: (path: string) => invoke<Suggestion[]>("suggestions", { path }),
  /** Asks the AI model which suggestions matter most here. Takes a while. */
  recommend: (path: string) => invoke<Recommendations>("recommend", { path }),
  previewSuggestion: (path: string, skill: SuggestionId) => invoke<PlanPreview>("preview_suggestion", { path, skill }),
  previewRequest: (path: string, request: string) => invoke<PlanPreview>("preview_request", { path, request }),
  /** The same new names in another style. Replaces the plan. */
  restyleNames: (planId: string, style: NamingStyle) => invoke<PlanPreview>("restyle_names", { planId, style }),
  /** Saves a read-only result (largest or oldest files) to History. */
  recordView: (planId: string) => invoke<void>("record_view", { planId }),
  /**
   * Applies a previewed plan, except the changes whose `step` is in `excluded`.
   * `skipClashes` is remembered for next time. Null if there was nothing to choose.
   */
  applyPlan: (planId: string, excluded: number[], skipClashes: boolean | null) =>
    invoke<RunResult>("apply_plan", { planId, excluded, skipClashes }).then((r) => filesChanged(r.runId, r)),
  stopRun: () => invoke<void>("stop_run"),
  undoRun: (runId: string) => invoke<UndoResult>("undo_run", { runId }).then((r) => filesChanged(runId, r)),
  /** What a run did to each file, and where the files are now. */
  runChanges: (runId: string) => invoke<RunChanges>("run_changes", { runId }),
  history: () => invoke<HistoryRun[]>("history"),

  reportStatus: () => invoke<ReportStatus>("report_status"),
  /** Opens the system folder picker. Null if the user cancels. */
  chooseReportFolder: () => invoke<string | null>("report_choose_folder"),
  startReport: (path: string) => invoke<void>("report_start", { path }),
  closeReport: () => invoke<void>("report_close"),
  renderReport: (showNames: boolean) => invoke<RenderedReport>("report_render", { showNames }),
  /** Asks where to save. Returns the file name, or null if the user cancels. */
  saveReport: (showNames: boolean) => invoke<string | null>("report_save", { showNames }),
  revealReport: () => invoke<void>("report_reveal"),

  settings: () => invoke<Settings>("settings"),
  removeFolder: (path: string) => invoke<Settings>("remove_folder", { path }),
  setHistoryDays: (days: number) => invoke<Settings>("set_history_days", { days }),
  openNotices: () => invoke<void>("open_notices"),
  clearHistory: () => invoke<Settings>("clear_history"),
};

const REPO = "https://github.com/umair13adil/tidyai";
export const PRIVACY_URL = "https://www.seednseeds.com/tidyai/privacy/";

/** A new GitHub issue with the task filled in. File names are never included. */
export function reportUrl(task: string): string {
  const body = `Task: ${task}\n\nWhat I asked for:\n\nWhat TidyAI suggested, and what was wrong with it:\n\n(This page is public. Leave out private file names.)`;
  return `${REPO}/issues/new?${new URLSearchParams({ title: "Problem with a result", body })}`;
}

/** Asks for a folder with the system picker. Null if the user cancels. */
export async function chooseFolder(): Promise<string | null> {
  const picked = await open({ directory: true, multiple: false, title: "Choose a folder for TidyAI" });
  return typeof picked === "string" ? picked : null;
}

/** Asks for a .gguf model file with the system picker. Null if the user cancels. */
export async function chooseModelFile(): Promise<string | null> {
  const picked = await open({
    multiple: false,
    directory: false,
    title: "Choose a GGUF model file",
    filters: [{ name: "GGUF model", extensions: ["gguf"] }],
  });
  return typeof picked === "string" ? picked : null;
}

// Screens that stay open have to show what a run or an undo did, wherever it was started.
const onChange = new Set<(runId: string) => void>();

/** Calls `fn` after TidyAI changed files. Returns a function that stops it. */
export function onFilesChanged(fn: (runId: string) => void): () => void {
  onChange.add(fn);
  return () => void onChange.delete(fn);
}

/** Tells every screen, and passes `result` on. */
export function filesChanged<T>(runId: string, result: T): T {
  onChange.forEach((fn) => fn(runId));
  return result;
}

export function useFilesChanged(fn: (runId: string) => void) {
  const latest = useRef(fn);
  latest.current = fn;
  useEffect(() => onFilesChanged((runId) => latest.current(runId)), []);
}

/** Counts the changes to files, with the new path of each file that the last one moved. */
export interface Refresh {
  count: number;
  moved: Map<string, string>;
}

export function useRefresh(): Refresh {
  const [refresh, setRefresh] = useState<Refresh>({ count: 0, moved: new Map() });
  useFilesChanged(async (runId) => {
    const run = await tidy.runChanges(runId).catch(() => null);
    const moved = new Map<string, string>();
    for (const c of run?.changes ?? []) {
      if (c.kind === "new" || !c.from) continue;
      if (c.state === "done") moved.set(c.from, c.to);
      if (c.state === "undone") moved.set(c.to, c.from);
    }
    setRefresh((r) => ({ count: r.count + 1, moved }));
  });
  return refresh;
}

// One shared copy of the model status, so every component sees the same value.
let current: ModelStatus = { state: "not_started" };
const listeners = new Set<(s: ModelStatus) => void>();
let subscribed = false;

function publish(status: ModelStatus) {
  current = status;
  listeners.forEach((l) => l(status));
}

function subscribe() {
  if (subscribed) return;
  subscribed = true;
  listen<ModelStatus>("model-status", (e) => publish(e.payload)).catch(() => {});
  tidy.modelStatus().then(publish).catch(() => {});
}

/** Live model status, updated as the download progresses. */
export function useModelStatus(): ModelStatus {
  const [status, setStatus] = useState<ModelStatus>(current);
  useEffect(() => {
    subscribe();
    listeners.add(setStatus);
    setStatus(current);
    return () => {
      listeners.delete(setStatus);
    };
  }, []);
  return status;
}

/** True if the AI model can answer. One that isn't loaded starts on its own. */
export function canAsk(status: ModelStatus): boolean {
  return status.state === "ready" || status.state === "asleep" || status.state === "warming_up";
}

/** Live state of the folder report. Null until the first answer arrives. */
export function useReportStatus(): ReportStatus | null {
  const [status, setStatus] = useState<ReportStatus | null>(null);
  useEffect(() => {
    let live = true;
    // Listen first, then ask, so no change in between is missed.
    const unlisten = listen<ReportStatus>("report-status", (e) => live && setStatus(e.payload));
    unlisten
      .then(() => tidy.reportStatus())
      .then((s) => live && setStatus((current) => current ?? s))
      .catch(() => live && setStatus({ state: "idle" }));
    return () => {
      live = false;
      unlisten.then((stop) => stop()).catch(() => {});
    };
  }, []);
  return status;
}

export function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function percentOf(d: { downloadedBytes: number; totalBytes: number }): number {
  return d.totalBytes === 0 ? 0 : Math.floor((d.downloadedBytes / d.totalBytes) * 100);
}

export function downloadPercent(status: ModelStatus): number {
  if (status.state !== "downloading") return 0;
  return percentOf(status);
}

/** "1 file", "25 files" */
export function countOf(n: number, noun: string): string {
  return `${n.toLocaleString()} ${noun}${n === 1 ? "" : "s"}`;
}

export function formatBytes(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e7) return `${Math.round(bytes / 1e6)} MB`;
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(1)} MB`;
  if (bytes >= 1e3) return `${Math.round(bytes / 1e3)} KB`;
  return `${bytes} B`;
}

/** "scanned 3 hours ago" */
export function describeScan({ scannedAt, outdated }: Scanned): string {
  const minutes = Math.floor((Date.now() - scannedAt) / 60_000);
  const ago = (n: number, unit: string) => `${countOf(n, unit)} ago`;
  const when =
    minutes < 1 ? "just now" : minutes < 60 ? ago(minutes, "minute") : minutes < 24 * 60 ? ago(Math.floor(minutes / 60), "hour") : ago(Math.floor(minutes / (24 * 60)), "day");
  return `scanned ${when}${outdated ? ", and changed since" : ""}`;
}

/** "120 MB of 2.5 GB · about 3 minutes left" */
export function describeDownload(d: { downloadedBytes: number; totalBytes: number; secondsLeft: number | null; paused: boolean }): string {
  if (d.downloadedBytes >= d.totalBytes) return "Checking the downloaded file";
  return `${formatBytes(d.downloadedBytes)} of ${formatBytes(d.totalBytes)} · ${d.paused ? "paused" : formatTimeLeft(d.secondsLeft)}`;
}

export function formatTimeLeft(seconds: number | null): string {
  if (seconds === null) return "working out time left";
  if (seconds < 60) return "less than a minute left";
  const minutes = Math.round(seconds / 60);
  return `about ${minutes} minute${minutes === 1 ? "" : "s"} left`;
}

/** "this PC: 16 GB memory, NVIDIA GeForce RTX 3060 (12 GB)" */
export function describeHardware(hw: Hardware): string {
  const parts = [`${hw.memoryGb} GB memory`];
  if (hw.gpu) parts.push(hw.gpu.dedicated ? `${hw.gpu.name} (${Math.round(hw.gpu.memoryGb)} GB)` : hw.gpu.name);
  else if (hw.cpu) parts.push(hw.cpu);
  return parts.join(", ");
}

/** What to tell the user when Undo could not put everything back. Null if it did. */
export function undoProblem(r: UndoResult): string | null {
  if (r.failed === 0) return null;
  return `${countOf(r.restored, "file")} put back. ${countOf(r.failed, "file")} couldn’t be put back, because ${r.failed === 1 ? "it is" : "they are"} open, missing, or the old name is taken. The list of files shows which. You can try Undo again.`;
}

/** "Qwen3 4B · Q4_K_M · 2.5 GB" */
export function describeModel(m: { name: string; quant: string | null; sizeBytes: number }): string {
  return [m.name, m.quant, formatBytes(m.sizeBytes)].filter(Boolean).join(" · ");
}
