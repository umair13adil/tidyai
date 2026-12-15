// Typed wrappers around Tidy's Rust commands.
import { invoke } from "@tauri-apps/api/core";

export interface FolderSummary {
  files: number;
  folders: number;
  total_bytes: number;
  by_extension: Record<string, number>;
}

export type Step =
  | { op: "create_folder"; path: string }
  | { op: "move"; from: string; to: string }
  | { op: "rename"; path: string; new_name: string };

export interface Plan {
  summary: string;
  steps: Step[];
}

export const summarizeFolder = (path: string) =>
  invoke<FolderSummary>("summarize_folder", { path });

export const checkPlan = (planJson: string, allowedRoots: string[]) =>
  invoke<Plan>("check_plan", { planJson, allowedRoots });
