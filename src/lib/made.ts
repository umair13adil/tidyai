/** Files that the window makes itself, such as videos. They are written in chunks to
 * a temporary file next to where they belong, and saved as one run in History. */
import { invoke } from "@tauri-apps/api/core";
import { canEncodeVideo, Mp4OutputFormat, StreamTarget, WebMOutputFormat, type OutputFormat, type StreamTargetChunk } from "mediabunny";
import { filesChanged } from "./service";
import type { RunResult } from "./types";

export interface Saved extends RunResult {
  files: string[];
}

export interface VideoKind {
  /** Only H.264 in MP4 plays on phones and in every chat app. */
  playsEverywhere: boolean;
  codec: "avc" | "vp9" | "vp8";
  extension: "mp4" | "webm";
  /** `long` writes as it goes. Otherwise the video stays in memory until it is done,
   * so its index comes first and apps can show it before all of it is loaded. */
  format: (long?: boolean) => OutputFormat;
}

/** The best video this computer can make at this size, or null if it can't make any. */
export async function videoKind(width: number, height: number): Promise<VideoKind | null> {
  if (await canEncodeVideo("avc", { width, height, bitrate: 5e6 })) {
    return { playsEverywhere: true, codec: "avc", extension: "mp4", format: (long) => new Mp4OutputFormat({ fastStart: long ? false : "in-memory" }) };
  }
  // VP8 first: WebKit on Linux makes VP9 files many times larger than asked for.
  for (const codec of ["vp8", "vp9"] as const) {
    if (await canEncodeVideo(codec, { width, height, bitrate: 5e6 })) {
      return { playsEverywhere: false, codec, extension: "webm", format: () => new WebMOutputFormat() };
    }
  }
  return null;
}

/** One file being made. Call `cancel` if it isn't finished, or it stays on the disk
 * until the next one is made in the same folder. */
export class MadeFile {
  private constructor(readonly id: string) {}

  /** It will be "TidyAI copies/<group>/<name>" in `folder`, with a number if that is taken. */
  static async begin(folder: string, group: string, name: string): Promise<MadeFile> {
    return new MadeFile(await invoke<string>("made_begin", { folder, group, name }));
  }

  write(position: number, bytes: Uint8Array): Promise<void> {
    return invoke("made_write", bytes, { headers: { "made-id": this.id, "made-at": String(position) } });
  }

  /** Where a mediabunny `Output` writes to. */
  target(): StreamTarget {
    const write = (c: StreamTargetChunk) => this.write(c.position, c.data);
    return new StreamTarget(new WritableStream({ write }), { chunked: true, chunkSize: 4 * 1024 * 1024 });
  }

  cancel(): Promise<void> {
    return invoke("made_cancel", { ids: [this.id] });
  }
}

/** Gives finished files their names. One undo covers all of them. */
export const saveMade = (files: MadeFile[], title: string, kind: string): Promise<Saved> =>
  invoke<Saved>("made_save", { ids: files.map((f) => f.id), title, kind }).then((r) => filesChanged(r.runId, r));
