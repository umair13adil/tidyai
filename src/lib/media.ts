/** Opens video files in the window, with the codecs of the system. Rust reads the
 * file in parts, so even a film of several GB needs little memory. */
import { invoke } from "@tauri-apps/api/core";
import { ALL_FORMATS, CanvasSink, CustomSource, Input, type InputVideoTrack } from "mediabunny";

const EXTENSIONS = /\.(mp4|mov|m4v|3gp|mkv|webm|avi|wmv|mpe?g|m2?ts|flv)$/i;
export const isVideo = (path: string) => EXTENSIONS.test(path);

/** A video in one of the user's folders. Call `dispose` when done. */
export function openVideo(path: string): Input {
  return new Input({
    formats: ALL_FORMATS,
    source: new CustomSource({
      getSize: () => invoke<number>("videos_size", { path }),
      read: async (start, end) => {
        const parts: Uint8Array[] = [];
        let at = start;
        while (at < end) {
          const part = new Uint8Array(await invoke<ArrayBuffer>("videos_read", { path, start: at, length: end - at }));
          if (part.length === 0) throw new Error("The video changed while TidyAI was reading it.");
          parts.push(part);
          at += part.length;
        }
        if (parts.length === 1) return parts[0];
        const all = new Uint8Array(end - start);
        let n = 0;
        for (const p of parts) {
          all.set(p, n);
          n += p.length;
        }
        return all;
      },
      maxCacheSize: 32 * 1024 * 1024,
      prefetchProfile: "fileSystem",
    }),
  });
}

/** Why a video can't be shown, in words for the user. */
export class CantOpen extends Error {}

function cantOpen(codec: string | null): CantOpen {
  return new CantOpen(
    codec === "hevc"
      ? "This video uses HEVC, which this computer can’t open. On Windows, “HEVC Video Extensions” from the Microsoft Store adds it."
      : "This computer can’t open this type of video.",
  );
}

/** The picture track, if this computer can decode it. */
export async function pictureTrack(input: Input): Promise<InputVideoTrack> {
  if (!(await input.canRead())) throw cantOpen(null);
  const track = await input.getPrimaryVideoTrack();
  if (!track || !(await track.canDecode())) throw cantOpen(track ? await track.getCodec() : null);
  return track;
}

type AnyCanvas = HTMLCanvasElement | OffscreenCanvas;

/** Stills from these places in the video, from 0 for the start to 1 for the end.
 * Without `seconds`, finding the end can mean reading all of a long video. */
async function stills(path: string, places: number[], max: number, seconds: number | null): Promise<AnyCanvas[]> {
  const input = openVideo(path);
  try {
    const track = await pictureTrack(input);
    const first = await track.getFirstTimestamp();
    const end = seconds ?? (await track.computeDuration());
    const [w, h] = [await track.getDisplayWidth(), await track.getDisplayHeight()];
    const scale = Math.min(1, max / Math.max(w, h));
    const sink = new CanvasSink(track, { width: Math.max(2, Math.round(w * scale)), height: Math.max(2, Math.round(h * scale)), fit: "fill" });
    const out: AnyCanvas[] = [];
    for await (const c of sink.canvasesAtTimestamps(places.map((p) => first + (end - first) * p))) {
      if (c) out.push(c.canvas);
    }
    if (out.length === 0) throw cantOpen(null);
    return out;
  } finally {
    input.dispose();
  }
}

function toJpeg(width: number, height: number, draw: (c: CanvasRenderingContext2D) => void): string {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  draw(canvas.getContext("2d")!);
  return canvas.toDataURL("image/jpeg", 0.85);
}

/** One still as a data URL. */
export async function still(path: string, place: number, max: number, seconds: number | null = null): Promise<string> {
  const [c] = await stills(path, [place], max, seconds);
  return toJpeg(c.width, c.height, (ctx) => ctx.drawImage(c, 0, 0));
}

/** Four moments in a two by two grid for the AI model, as a JPG in base64. */
export async function moments(path: string, seconds: number | null): Promise<string> {
  const list = await stills(path, [0.1, 0.37, 0.63, 0.9], 384, seconds);
  const [w, h] = [list[0].width, list[0].height];
  const url = toJpeg(w * 2, h * 2, (ctx) => {
    for (let i = 0; i < 4; i++) ctx.drawImage(list[Math.min(i, list.length - 1)], (i % 2) * w, Math.floor(i / 2) * h, w, h);
  });
  return url.slice(url.indexOf(",") + 1);
}
