// Calls to the Files view of TidyAI's Rust core (src-tauri/src/files.rs).

import { invoke } from "@tauri-apps/api/core";

export type FileOrder = "oldest" | "newest" | "recently_opened" | "least_used" | "largest" | "type";
export type FileView = "list" | "details" | "grid" | "sections";

export interface FileRow {
  path: string;
  name: string;
  /** The subfolder it is in. Empty at the top. */
  folder: string;
  kind: string;
  sizeBytes: number;
  /** Unix seconds, as are the other dates. */
  created: number;
  modified: number;
  /** Null if the system has no record of it. */
  opened: number | null;
  /** A picture that can be shown without downloading it. */
  picture: boolean;
  section: string;
}

export interface FileList {
  order: FileOrder;
  view: FileView;
  /** The first files in this order. */
  files: FileRow[];
  total: number;
  /** Every section, also of files that are not in `files`. */
  sections: { label: string; count: number }[];
  /** Files of apps and code projects, which are left out. */
  programFiles: number;
  /** How many of the files the system remembers being opened. */
  openedKnown: number;
}

/** The first `limit` files. The order is remembered. Null uses the last one. */
export const listFiles = (path: string, order: FileOrder | null, limit: number) => invoke<FileList>("list_files", { path, order, limit });

export const setFileView = (view: FileView) => invoke<void>("set_file_view", { view });
