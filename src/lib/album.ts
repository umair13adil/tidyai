// Calls to the memories TidyAI keeps (src-tauri/src/album.rs).

import { invoke } from "@tauri-apps/api/core";
import type { LookName, Photo, Shape, Style } from "./memories";
import type { TrackId } from "./music";
import type { Moment } from "./pictures";

/** The choices for a memory, kept with it so the next one starts the same. */
export interface Setup {
  output: "video" | "picture";
  style: Style;
  shape: Shape;
  look: LookName;
  title: string;
  subtitle: string;
  dates: boolean;
  /** Paths of photos that were left out. */
  left: string[];
  music: TrackId | null;
}

export interface Work {
  path: string;
  /** Seconds since 1970. */
  at: number;
}

export interface Kept {
  id: string;
  folder: string;
  folderName: string;
  kind: Moment["kind"];
  title: string;
  subtitle: string;
  /** The photos that are still there. */
  photos: { path: string; date: string | null }[];
  missing: number;
  at: number;
  setup: Partial<Setup> | null;
  /** Newest first. */
  made: Work[];
  /** Why it can't be opened now. */
  away: string | null;
}

export const album = {
  list: () => invoke<Kept[]>("album_list"),
  /** Keeps moments, and returns them in the same order. */
  keep: (folder: string, moments: Moment[], chosen: boolean) =>
    invoke<Kept[]>("album_keep", {
      folder,
      moments: moments.map((m) => ({ ...m, photos: m.photos.map(({ path, date }) => ({ path, date })), chosen })),
    }),
  made: (id: string, path: string, setup: Setup) => invoke<void>("album_made", { id, path, setup }),
  moved: (moves: [string, string][]) => invoke<void>("album_moved", { moves }),
  remove: (id: string) => invoke<void>("album_remove", { id }),
  /** The photos of a memory with their sizes and faces. */
  open: (m: Kept) => invoke<Photo[]>("moments_photos", { scope: { folder: m.folder, subfolders: true, only: m.photos.map((p) => p.path) } }),
  /** One of the files made from a memory. */
  read: async (path: string) => new Uint8Array(await invoke<ArrayBuffer>("album_read", { path })),
};
