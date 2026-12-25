// Calls to the Videos part of TidyAI's Rust core (src-tauri/src/videos/), and the
// edited copies that the window makes.

import { invoke } from "@tauri-apps/api/core";
import { Conversion, Mp4OutputFormat, Output, type ConversionVideoOptions } from "mediabunny";
import { MadeFile, saveMade, videoKind, type Saved } from "./made";
import { CantOpen, moments, openVideo, pictureTrack } from "./media";
import type { Look, PictureFile, PicturePreview } from "./pictures";
import { errorText } from "./service";
import type { Scanned } from "./types";

export type Kind = "camera" | "chat" | "screen" | "meeting" | "episode" | "film" | "lesson" | "other";

export interface FilmInfo {
  title: string;
  year: number | null;
  /** From the list of films in TidyAI. Empty if the film isn't in it. */
  genres: string[];
}

export interface VideoFile extends PictureFile {
  seconds: number | null;
  width: number;
  height: number;
  codec: string | null;
  camera: string | null;
  hasLocation: boolean;
  kind: Kind;
  /** "YYYY-MM-DD HH.MM.SS" */
  taken: string;
  /** The date is only that of the file. */
  dateUnsure: boolean;
  film: FilmInfo | null;
  look: Look | null;
}

export type Action =
  | {
      kind:
        | "by_kind"
        | "by_month"
        | "rename_by_date"
        | "sort_episodes"
        | "clean_names"
        | "films_by_genre"
        | "films_by_year"
        | "films_by_decade"
        | "copies"
        | "short"
        | "strip_details"
        | "by_subject"
        | "describe";
    }
  | { kind: "rename_by_content"; with_date: boolean };

export interface Suggestion {
  title: string;
  reason: string;
  action: Action;
  only: string[];
}

export interface Group {
  kind: Kind;
  label: string;
  count: number;
  bytes: number;
}

export interface Listing extends Scanned {
  videos: VideoFile[];
  groups: Group[];
  suggestions: Suggestion[];
  onlineOnly: number;
  cutOff: boolean;
}

export interface Scope {
  folder: string;
  subfolders: boolean;
  /** Only these videos. Empty means all. */
  only: string[];
  /** The user chose them one by one. */
  picked: boolean;
}

export const videos = {
  list: (folder: string, subfolders: boolean, canSee: boolean) => invoke<Listing>("videos_list", { folder, subfolders, canSee }),
  find: (scope: Scope, query: string) => invoke<string[]>("videos_find", { scope, query }),
  preview: (scope: Scope, action: Action) => invoke<PicturePreview>("videos_preview", { scope, action }),
  /** Shows moments from a video to the AI model, which remembers what it saw. */
  look: async (v: VideoFile) => invoke<Look | null>("videos_look", { path: v.path, stills: await moments(v.path, v.seconds) }),
  /** How many videos have a saved description. */
  seen: () => invoke<number>("videos_seen"),
  forget: () => invoke<void>("videos_forget"),
};

/** Actions that need the AI model to look at each video first. */
export const needsLook = (a: Action) => ["rename_by_content", "by_subject", "describe"].includes(a.kind);

export function length(seconds: number | null): string {
  if (seconds === null) return "";
  const s = Math.max(1, Math.round(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
}

// ------------------------------------------------------------------- copies ---

/** Edited copies. Originals stay as they are. */
export type Make = "small" | "full_hd" | "mp4" | "mute" | "sound";

export const makes: Record<Make, { title: string; group: string }> = {
  small: { title: "Make smaller copies for sharing", group: "Smaller videos" },
  full_hd: { title: "Make Full HD copies", group: "Full HD" },
  mp4: { title: "Convert to MP4", group: "As MP4" },
  mute: { title: "Remove the sound", group: "Without sound" },
  sound: { title: "Save only the sound", group: "Sound" },
};

/** Width and height with the shorter side at most `max`. Encoders need even numbers. */
function fit(w: number, h: number, max: number): { width: number; height: number } {
  const scale = Math.min(1, max / Math.min(w, h));
  const even = (n: number) => Math.max(2, Math.round((n * scale) / 2) * 2);
  return { width: even(w), height: even(h) };
}

export interface MadeResult {
  saved: Saved | null;
  /** File names with the reason. */
  skipped: { name: string; why: string }[];
  stopped: boolean;
}

export interface MakeProgress {
  index: number;
  name: string;
  /** From 0 to 1, over all videos. */
  done: number;
}

/** A reason TidyAI words itself, so it can be shown as it is. */
class Reason extends Error {}

const stem = (name: string) => name.replace(/\.[^.]*$/, "");

/** Makes one copy. Throws with a reason the user can read. */
async function makeOne(v: VideoFile, folder: string, make: Make, stop: AbortSignal, progress: (p: number) => void): Promise<MadeFile> {
  const input = openVideo(v.path);
  let file: MadeFile | null = null;
  try {
    if (!(await input.canRead())) throw new Reason("This computer can’t open this type of video.");
    const sound = await input.getPrimaryAudioTrack();
    let extension = "m4a";
    let format = new Mp4OutputFormat({ fastStart: false }) as ConstructorParameters<typeof Output>[0]["format"];
    let video: ConversionVideoOptions = { discard: true };
    if (make === "sound") {
      if (!sound) throw new Reason("It has no sound.");
    } else {
      const track = await pictureTrack(input);
      const [w, h] = [await track.getDisplayWidth(), await track.getDisplayHeight()];
      if (make === "full_hd" && Math.min(w, h) <= 1080) throw new Reason("It is Full HD or smaller already.");
      const size = fit(w, h, make === "small" ? 720 : make === "full_hd" ? 1080 : Infinity);
      const kind = await videoKind(size.width, size.height);
      if (!kind) throw new Reason("This computer can’t make videos of this size.");
      if (make === "mp4" && !kind.playsEverywhere) throw new Reason("This computer can’t make MP4 videos.");
      ({ extension } = kind);
      format = kind.format(true);
      const pixels = size.width * size.height;
      video =
        make === "small" || make === "full_hd"
          ? { ...size, fit: "fill", codec: kind.codec, bitrate: Math.round(Math.max(4e5, pixels * (make === "small" ? 2.2 : 2.6))), forceTranscode: true }
          : // The picture is copied as it is if the new file can hold it.
            { codec: kind.codec };
    }
    file = await MadeFile.begin(folder, makes[make].group, `${stem(v.name)}.${extension}`);
    let bytes = 0;
    const write = file.write.bind(file);
    file.write = (at, part) => {
      bytes = Math.max(bytes, at + part.length);
      return write(at, part);
    };
    const audio = make === "mute" ? { discard: true } : extension === "webm" ? { codec: "opus" as const, bitrate: 128_000 } : { codec: "aac" as const, bitrate: 128_000 };
    const work = await Conversion.init({
      input,
      output: new Output({ format, target: file.target() }),
      tracks: "primary",
      video,
      audio,
      // Copies are for sharing, so they don't say where or with what it was recorded.
      tags: {},
      showWarnings: false,
    });
    if (!work.isValid) throw new Reason("This computer can’t convert this video.");
    if (sound && make !== "mute" && work.discardedTracks.some((d) => d.track.isAudioTrack())) throw new Reason("This computer can’t convert its sound.");
    work.onProgress = progress;
    const cancel = () => void work.cancel();
    stop.addEventListener("abort", cancel);
    try {
      stop.throwIfAborted();
      await work.execute();
    } finally {
      stop.removeEventListener("abort", cancel);
    }
    if (make === "small" && bytes >= v.sizeBytes) throw new Reason("It is already small.");
    const done = file;
    file = null;
    return done;
  } finally {
    input.dispose();
    await file?.cancel().catch(() => {});
  }
}

/** Codec errors are for developers. Errors from Rust are plain text for the user. */
function reason(err: unknown): string {
  if (err instanceof Reason || err instanceof CantOpen || typeof err === "string") return errorText(err);
  console.warn(err);
  return "This computer can’t convert this video.";
}

/** Makes copies one after the other and saves them as one run with one undo. */
export async function makeCopies(list: VideoFile[], folder: string, make: Make, stop: AbortSignal, onProgress: (p: MakeProgress) => void): Promise<MadeResult> {
  const files: MadeFile[] = [];
  const skipped: MadeResult["skipped"] = [];
  // Long videos take longer, so progress counts bytes instead of files.
  const total = list.reduce((n, v) => n + v.sizeBytes, 0) || 1;
  let before = 0;
  for (const [index, v] of list.entries()) {
    if (stop.aborted) break;
    const tell = (p: number) => onProgress({ index, name: v.name, done: (before + v.sizeBytes * p) / total });
    tell(0);
    try {
      files.push(await makeOne(v, folder, make, stop, tell));
    } catch (err) {
      if (stop.aborted) break;
      skipped.push({ name: v.name, why: reason(err) });
    }
    before += v.sizeBytes;
  }
  const n = files.length;
  const saved = n > 0 ? await saveMade(files, `${makes[make].title}: ${n.toLocaleString()} ${n === 1 ? "video" : "videos"}`, "videos") : null;
  return { saved, skipped, stopped: stop.aborted };
}
