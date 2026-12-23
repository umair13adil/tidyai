// Calls to the Images part of TidyAI's Rust core (src-tauri/src/pictures/).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { isVideo, still } from "./media";
import { errorText } from "./service";
import type { Photo } from "./memories";
import type { ModelDownload, PlanPreview } from "./types";

export interface PictureFile {
  path: string;
  name: string;
  /** The subfolder it is in. Empty at the top. */
  folder: string;
  sizeBytes: number;
}

export interface Listing {
  pictures: PictureFile[];
  /** Only in the cloud, so left out. */
  onlineOnly: number;
  cutOff: boolean;
}

export interface Look {
  title: string;
  description: string;
  kind: string;
  tags: string[];
}

export interface PictureDetails {
  width: number;
  height: number;
  /** "YYYY-MM-DD HH.MM.SS" */
  taken: string | null;
  camera: string | null;
  hasLocation: boolean;
  look: Look | null;
}

export type Edit =
  | { kind: "resize"; max: number }
  | { kind: "convert"; format: "jpg" | "png" }
  | { kind: "rotate"; turn: "right" | "left" | "half" }
  | { kind: "compress" | "mirror" | "square" | "gray" | "enhance" | "strip_details" };

export type Action =
  | { kind: "rename_by_content"; with_date: boolean }
  | { kind: "edit"; edit: Edit }
  | { kind: "sort_by_subject" | "describe" | "read_text" | "group_by_month" | "rename_by_date" | "similar" | "blurry" | "pdf" };

export type Understood = { kind: "find"; query: string } | { kind: "do"; action: Action } | { kind: "nothing" };

export interface Scope {
  folder: string;
  subfolders: boolean;
  /** Only these pictures. Empty means all. */
  only: string[];
}

export interface PicturePreview extends PlanPreview {
  /** [step, picture] */
  sources: [number, string][];
}

export interface Found {
  paths: string[];
  looked: number;
  failed: number;
  stopped: boolean;
}

export interface Moment {
  kind: "this_week" | "trip" | "day" | "year" | "years" | "people";
  title: string;
  subtitle: string;
  photos: Photo[];
}

export interface Moments {
  moments: Moment[];
  looked: number;
  failed: number;
  stopped: boolean;
}

/** What TidyAI keeps about pictures: how many it described, and checked for faces. */
export interface Remembered {
  described: number;
  checkedForFaces: number;
}

export interface VisionStatus {
  ready: boolean;
  totalBytes: number;
  downloadedBytes: number;
  started: boolean;
  lowMemory: boolean;
}

export const pictures = {
  list: (folder: string, subfolders: boolean) => invoke<Listing>("pictures_list", { folder, subfolders }),
  details: (path: string) => invoke<PictureDetails>("pictures_details", { path }),
  /** Asks the AI model about one picture. Without a question it copies the text in it. */
  askOne: (path: string, question: string | null) => invoke<string>("pictures_ask_one", { path, question }),
  find: (scope: Scope, query: string) => invoke<Found>("pictures_find", { scope, query }),
  understand: (request: string) => invoke<Understood>("pictures_understand", { request }),
  preview: (scope: Scope, action: Action, request: string | null) => invoke<PicturePreview>("pictures_preview", { scope, action, request }),
  seen: () => invoke<Remembered>("pictures_seen"),
  forget: () => invoke<void>("pictures_forget"),
  /** Whether TidyAI looks for faces to offer memories. Pass a value to change it. */
  momentsOffered: (on: boolean | null = null) => invoke<boolean>("moments_offered", { on }),
  /** Whether the folder has photos of people. A new call ends the one before it. */
  hasPeople: (folder: string, subfolders: boolean) => invoke<boolean>("moments_people", { folder, subfolders }),
  moments: (scope: Scope) => invoke<Moments>("moments_find", { scope }),
  /** What a memory needs to know about photos the user chose, oldest first. */
  momentPhotos: (scope: Scope) => invoke<Photo[]>("moments_photos", { scope }),
  visionStatus: () => invoke<VisionStatus>("vision_status"),
  removeVision: () => invoke<void>("remove_vision"),
};

// ---------------------------------------------------------------- thumbnails ---

const cache = new Map<string, string>();
const MAX_CACHED = 1200;
const waiting: (() => void)[] = [];
let active = 0;

/** A small version of a picture, or a still from a video, as a data URL. A few load at a time, newest first. */
export async function thumbnail(path: string, max: number, wanted: () => boolean = () => true): Promise<string | null> {
  const key = `${max}:${path}`;
  const hit = cache.get(key);
  if (hit) return hit;
  if (active >= 3) await new Promise<void>((go) => waiting.push(go));
  active++;
  try {
    // It may have been scrolled away while it waited.
    if (!wanted()) return null;
    // A bit into the video, because many start black.
    const url = isVideo(path) ? await still(path, 0.1, max) : `data:image/jpeg;base64,${await invoke<string>("pictures_thumb", { path, max })}`;
    if (cache.size >= MAX_CACHED) cache.delete(cache.keys().next().value!);
    cache.set(key, url);
    return url;
  } finally {
    active--;
    waiting.pop()?.();
  }
}

/** Call after files changed, because another picture can have the same path now. */
export function forgetThumbnails() {
  cache.clear();
}

// -------------------------------------------------------- the model that sees ---

/** Whether the model for pictures is here, and its download. */
export function useVision() {
  const [status, setStatus] = useState<VisionStatus | null>(null);
  const [download, setDownload] = useState<ModelDownload | null>(null);
  const [downloading, setDownloading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(() => pictures.visionStatus().then(setStatus), []);
  useEffect(() => {
    reload().catch((err) => setError(errorText(err)));
    const stop = listen<ModelDownload>("vision-download", (e) => setDownload(e.payload));
    return () => void stop.then((f) => f());
  }, [reload]);

  async function start() {
    setDownloading(true);
    setError(null);
    try {
      await invoke<void>("start_vision_download");
    } catch (err) {
      setError(errorText(err));
    } finally {
      setDownloading(false);
      setDownload(null);
      reload().catch(() => {});
    }
  }

  return { status, download, downloading, error, start, reload, pause: () => void invoke("pause_vision_download") };
}
