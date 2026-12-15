// The UI talks to Tidy only through this interface. Today it is backed by an
// in-memory mock so every screen can be built and reviewed with `pnpm dev` in a
// browser. As each Rust command lands (scan, plan, apply, undo, model download),
// swap the matching method for an `invoke()` call in `api.ts`.

import { useEffect, useState } from "react";
import { mockService } from "./mock";
import type {
  FolderSnapshot,
  Hardware,
  HistoryRun,
  ModelInfo,
  ModelStatus,
  PlanPreview,
  RunResult,
  Settings,
  SuggestedFolder,
  Suggestion,
  SuggestionId,
} from "./types";

export interface TidyService {
  getHardware(): Promise<Hardware>;
  getModel(): Promise<ModelInfo>;

  modelStatus(): ModelStatus;
  onModelStatus(listener: (status: ModelStatus) => void): () => void;
  startModelDownload(): void;
  pauseModelDownload(paused: boolean): void;
  retryModelDownload(): void;
  useSmallerModel(): void;

  suggestedFolders(): Promise<SuggestedFolder[]>;
  scanFolder(folderId: string): Promise<FolderSnapshot>;
  suggestions(folderId: string): Promise<Suggestion[]>;
  previewSuggestion(folderId: string, suggestion: SuggestionId): Promise<PlanPreview>;
  previewRequest(folderId: string, request: string): Promise<PlanPreview>;
  applyPlan(planId: string): Promise<RunResult>;
  undoRun(runId: string): Promise<void>;
  history(): Promise<HistoryRun[]>;

  settings(): Promise<Settings>;
  removeFolder(path: string): Promise<Settings>;
  setCrashReports(on: boolean): Promise<Settings>;
  clearHistory(): Promise<Settings>;
}

export const tidy: TidyService = mockService;

/** Live model status, updated as the download progresses. */
export function useModelStatus(): ModelStatus {
  const [status, setStatus] = useState<ModelStatus>(() => tidy.modelStatus());
  useEffect(() => tidy.onModelStatus(setStatus), []);
  return status;
}

export function downloadPercent(status: ModelStatus): number {
  if (status.state !== "downloading" || status.totalBytes === 0) return 0;
  return Math.floor((status.downloadedBytes / status.totalBytes) * 100);
}

export function formatBytes(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e7) return `${Math.round(bytes / 1e6)} MB`;
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(1)} MB`;
  if (bytes >= 1e3) return `${Math.round(bytes / 1e3)} KB`;
  return `${bytes} B`;
}

export function formatTimeLeft(seconds: number | null): string {
  if (seconds === null) return "working out time left";
  if (seconds < 60) return "less than a minute left";
  const minutes = Math.round(seconds / 60);
  return `about ${minutes} minute${minutes === 1 ? "" : "s"} left`;
}
