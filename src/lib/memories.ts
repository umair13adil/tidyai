/** Draws memories: a set of photos as one picture or as frames of a video. The
 * preview and the saved file use the same code, so they look the same. */

import { AudioBufferSource, BufferTarget, canEncodeAudio, CanvasSource, Output } from "mediabunny";
import type { VideoKind } from "./made";
import { connectWithFade } from "./music";
import { thumbnail } from "./pictures";

export interface Face {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Photo {
  path: string;
  name: string;
  /** "YYYY-MM-DD", if known. */
  date: string | null;
  width: number;
  height: number;
  /** Parts of the picture, from 0 to 1. */
  faces: Face[];
}

export const shapes = {
  story: { label: "Story", detail: "WhatsApp Status, Reels", w: 1080, h: 1920 },
  post: { label: "Post", detail: "Facebook, Instagram", w: 1080, h: 1350 },
  square: { label: "Square", detail: "Works in any chat", w: 1080, h: 1080 },
  wide: { label: "Wide", detail: "TV and computer", w: 1920, h: 1080 },
} as const;
export type Shape = keyof typeof shapes;

export const styles = {
  classic: { label: "Classic", detail: "Clean and simple" },
  polaroid: { label: "Instant photos", detail: "A pile of prints" },
  film: { label: "Film strip", detail: "Like an old camera roll" },
  scrapbook: { label: "Scrapbook", detail: "Taped on paper" },
} as const;
export type Style = keyof typeof styles;

export const looks = {
  original: "Original",
  warm: "Warm",
  faded: "Faded",
  vintage: "Vintage",
  mono: "Black and white",
} as const;
export type LookName = keyof typeof looks;

interface Loaded {
  image: HTMLCanvasElement;
  /** The same picture in a few pixels. Drawn large, it is a soft background. */
  soft: HTMLCanvasElement;
  ratio: number;
  /** The part with all faces, or the middle. */
  focus: Face;
  hasFaces: boolean;
  date: string | null;
}

export interface Scene {
  photos: Loaded[];
  title: string;
  subtitle: string;
  dates: boolean;
  style: Style;
  look: LookName;
  w: number;
  h: number;
}

type Ctx = CanvasRenderingContext2D;
interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

const SERIF = 'Georgia, "Times New Roman", serif';
const HAND = '"Segoe Print", "Bradley Hand", Noteworthy, "Comic Sans MS", cursive';

// ----------------------------------------------------------------- loading ---

function canvas(w: number, h: number): [HTMLCanvasElement, Ctx] {
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(w));
  c.height = Math.max(1, Math.round(h));
  return [c, c.getContext("2d", { willReadFrequently: false })!];
}

/** Opens a photo at the size a video needs, with its colors changed for `look`. */
export async function load(photo: Photo, look: LookName, max = 1600): Promise<Loaded> {
  const url = await thumbnail(photo.path, max);
  const img = new Image();
  img.src = url ?? "";
  await img.decode();
  const [image, ctx] = canvas(img.naturalWidth, img.naturalHeight);
  ctx.drawImage(img, 0, 0);
  recolor(ctx, image.width, image.height, look);
  const [soft, s] = canvas(24, Math.max(4, (24 * image.height) / image.width));
  s.imageSmoothingQuality = "high";
  s.drawImage(image, 0, 0, soft.width, soft.height);
  const f = photo.faces;
  const left = Math.min(...f.map((b) => b.x));
  const top = Math.min(...f.map((b) => b.y));
  const focus =
    f.length > 0
      ? { x: left, y: top, w: Math.max(...f.map((b) => b.x + b.w)) - left, h: Math.max(...f.map((b) => b.y + b.h)) - top }
      : { x: 0.35, y: 0.3, w: 0.3, h: 0.3 };
  return { image, soft, ratio: image.width / image.height, focus, hasFaces: f.length > 0, date: photo.date };
}

function recolor(ctx: Ctx, w: number, h: number, look: LookName) {
  if (look === "original") return;
  const data = ctx.getImageData(0, 0, w, h);
  const p = data.data;
  // Each look mixes in some gray, then bends every channel.
  const [gray, r, g, b] = {
    warm: [0.08, [6, 1.05], [2, 1.0], [-4, 0.9]],
    faded: [0.3, [38, 0.82], [34, 0.82], [40, 0.78]],
    vintage: [0.35, [30, 0.94], [16, 0.88], [8, 0.72]],
    mono: [1, [0, 1.03], [0, 1.03], [0, 1.03]],
  }[look] as [number, [number, number], [number, number], [number, number]];
  const curve = ([add, times]: [number, number]) => Uint8ClampedArray.from({ length: 256 }, (_, i) => add + i * times);
  const [cr, cg, cb] = [curve(r), curve(g), curve(b)];
  for (let i = 0; i < p.length; i += 4) {
    const y = p[i] * 0.3 + p[i + 1] * 0.59 + p[i + 2] * 0.11;
    p[i] = cr[(p[i] + (y - p[i]) * gray) | 0];
    p[i + 1] = cg[(p[i + 1] + (y - p[i + 1]) * gray) | 0];
    p[i + 2] = cb[(p[i + 2] + (y - p[i + 2]) * gray) | 0];
  }
  ctx.putImageData(data, 0, 0);
}

// ----------------------------------------------------------------- helpers ---

const clamp = (v: number, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v));
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const smooth = (t: number) => {
  const c = clamp(t);
  return c * c * (3 - 2 * c);
};
/** Goes a little too far and comes back, like something that lands. */
const land = (t: number) => {
  const c = clamp(t) - 1;
  return 1 + 2.2 * c * c * c + 1.2 * c * c;
};
/** Always the same number from -1 to 1 for the same input. */
const random = (n: number) => {
  const v = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return (v - Math.floor(v)) * 2 - 1;
};

/** The part of the photo that fills a box of this ratio, kept on the faces. */
function crop(p: Loaded, ratio: number, zoom = 1): Rect {
  const { width: iw, height: ih } = p.image;
  const w = Math.min(iw, ih * ratio) / zoom;
  const h = w / ratio;
  const cx = (p.focus.x + p.focus.w / 2) * iw;
  // A bit of room above the heads looks better than below the chins.
  const cy = (p.focus.y + p.focus.h / 2) * ih + (p.hasFaces ? h * 0.06 : 0);
  return { x: clamp(cx - w / 2, 0, iw - w), y: clamp(cy - h / 2, 0, ih - h), w, h };
}

/** Whether a photo can fill this shape without losing a face or most of itself. */
function fills(p: Loaded, ratio: number): boolean {
  const c = crop(p, ratio);
  const { width: iw, height: ih } = p.image;
  const kept = (c.w * c.h) / (iw * ih);
  const f = p.focus;
  const inside = f.x * iw >= c.x - 1 && f.y * ih >= c.y - 1 && (f.x + f.w) * iw <= c.x + c.w + 1 && (f.y + f.h) * ih <= c.y + c.h + 1;
  return kept > 0.55 && (inside || !p.hasFaces);
}

function drawCover(ctx: Ctx, p: Loaded, box: Rect, zoom = 1) {
  const c = crop(p, box.w / box.h, zoom);
  ctx.drawImage(p.image, c.x, c.y, c.w, c.h, box.x, box.y, box.w, box.h);
}

function contain(ratio: number, box: Rect): Rect {
  const w = Math.min(box.w, box.h * ratio);
  const h = w / ratio;
  return { x: box.x + (box.w - w) / 2, y: box.y + (box.h - h) / 2, w, h };
}

const inset = (b: Rect, by: number): Rect => ({ x: b.x + by, y: b.y + by, w: b.w - 2 * by, h: b.h - 2 * by });

function shadow(ctx: Ctx, blur: number, down: number, strength: number) {
  // Shadows ignore the scale of the canvas, so the preview needs smaller ones.
  const scale = Math.abs(ctx.getTransform().a) + Math.abs(ctx.getTransform().b);
  ctx.shadowColor = `rgba(20, 12, 6, ${strength})`;
  ctx.shadowBlur = blur * scale;
  ctx.shadowOffsetY = down * scale;
}

const noShadow = (ctx: Ctx) => {
  ctx.shadowColor = "transparent";
};

/** Text that gets smaller until it fits, on up to `lines` lines. Returns its height. */
function write(ctx: Ctx, text: string, x: number, y: number, o: { size: number; width: number; font: string; color: string; weight?: string; lines?: number; draw?: boolean }): number {
  if (!text.trim()) return 0;
  const words = text.trim().split(/\s+/);
  let rows: string[] = [];
  let size = o.size;
  for (; ; size *= 0.92) {
    ctx.font = `${o.weight ?? "400"} ${size}px ${o.font}`;
    rows = [];
    for (const w of words) {
      const last = rows.length - 1;
      if (last >= 0 && ctx.measureText(`${rows[last]} ${w}`).width <= o.width) rows[last] += ` ${w}`;
      else rows.push(w);
    }
    if (size < o.size * 0.35 || (rows.length <= (o.lines ?? 1) && rows.every((r) => ctx.measureText(r).width <= o.width))) break;
  }
  if (o.draw !== false) {
    ctx.fillStyle = o.color;
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    rows.forEach((r, i) => ctx.fillText(r, x, y + i * size * 1.22, o.width));
  }
  return rows.length * size * 1.22;
}

const months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const monthYear = (date: string) => `${months[Number(date.slice(5, 7)) - 1]} ${date.slice(0, 4)}`;

/** Splits photos over rows so that they fill the box with as little cropping as possible. */
export function arrange(ratios: number[], box: Rect, gap: number): Rect[] {
  const n = ratios.length;
  let best: { cost: number; rows: number[][] } | null = null;
  // Each bit says whether a new row starts after that photo.
  for (let cuts = 0; cuts < 1 << (n - 1); cuts++) {
    const rows: number[][] = [[0]];
    for (let i = 1; i < n; i++) {
      if (cuts & (1 << (i - 1))) rows.push([i]);
      else rows[rows.length - 1].push(i);
    }
    const free = box.h - gap * (rows.length - 1);
    const natural = rows.map((r) => (box.w - gap * (r.length - 1)) / r.reduce((s, i) => s + ratios[i], 0));
    const total = natural.reduce((s, h) => s + h, 0);
    const uneven = Math.max(...natural) / Math.min(...natural);
    const cost = Math.abs(Math.log(total / free)) * 3 + Math.log(uneven) * 1.3;
    if (!best || cost < best.cost) best = { cost, rows };
  }
  const rows = best!.rows;
  const natural = rows.map((r) => (box.w - gap * (r.length - 1)) / r.reduce((s, i) => s + ratios[i], 0));
  const stretch = (box.h - gap * (rows.length - 1)) / natural.reduce((s, h) => s + h, 0);
  const out: Rect[] = [];
  let y = box.y;
  rows.forEach((r, k) => {
    const h = natural[k] * stretch;
    const wide = box.w - gap * (r.length - 1);
    const sum = r.reduce((s, i) => s + ratios[i], 0);
    let x = box.x;
    for (const i of r) {
      const w = (wide * ratios[i]) / sum;
      out.push({ x, y, w, h });
      x += w + gap;
    }
    y += h + gap;
  });
  return out;
}

// ------------------------------------------------------------- backgrounds ---

const made = new Map<string, HTMLCanvasElement>();

/** Backgrounds are drawn once and reused for every frame. */
function backdrop(ctx: Ctx, s: Scene, kind: "paper" | "table" | "film" | "white") {
  const key = `${kind} ${s.w}x${s.h}`;
  let c = made.get(key);
  if (!c) {
    if (made.size > 8) made.clear();
    c = paint(kind, s.w, s.h);
    made.set(key, c);
  }
  ctx.drawImage(c, 0, 0, s.w, s.h);
}

function paint(kind: "paper" | "table" | "film" | "white", w: number, h: number): HTMLCanvasElement {
  const [c, x] = canvas(w, h);
  const [inner, outer] = { paper: ["#f6eedd", "#e2d3b5"], table: ["#8b6446", "#3f281a"], film: ["#1d1a18", "#0c0a09"], white: ["#ffffff", "#faf8f4"] }[kind];
  const glow = x.createRadialGradient(w / 2, h * 0.42, 0, w / 2, h / 2, Math.hypot(w, h) * 0.6);
  glow.addColorStop(0, inner);
  glow.addColorStop(1, outer);
  x.fillStyle = glow;
  x.fillRect(0, 0, w, h);
  if (kind === "table") {
    // Boards with a little grain.
    const board = w / (w > h ? 9 : 6);
    for (let i = 0; i * board < w; i++) {
      x.fillStyle = `rgba(${random(i) > 0 ? "255, 214, 170" : "0, 0, 0"}, ${0.03 + Math.abs(random(i + 9)) * 0.05})`;
      x.fillRect(i * board, 0, board, h);
      x.fillStyle = "rgba(20, 10, 4, 0.5)";
      x.fillRect(i * board - 1.5, 0, 3, h);
      for (let k = 0; k < 14; k++) {
        const gx = i * board + (random(i * 31 + k) * 0.5 + 0.5) * board;
        x.strokeStyle = "rgba(30, 14, 6, 0.13)";
        x.lineWidth = 1 + Math.abs(random(k + i * 7)) * 2;
        x.beginPath();
        x.moveTo(gx, 0);
        x.bezierCurveTo(gx + random(k) * 14, h * 0.3, gx + random(k + 3) * 14, h * 0.7, gx + random(k + 5) * 8, h);
        x.stroke();
      }
    }
  }
  if (kind === "paper") {
    for (let i = 0; i < 2600; i++) {
      x.fillStyle = random(i + 0.3) > 0 ? "rgba(120, 90, 50, 0.07)" : "rgba(255, 255, 255, 0.25)";
      const d = 1 + Math.abs(random(i)) * 3;
      x.fillRect((random(i * 3 + 1) * 0.5 + 0.5) * w, (random(i * 5 + 2) * 0.5 + 0.5) * h, d, d);
    }
  }
  return c;
}

let grain: HTMLCanvasElement | null = null;

/** Dust, soft corners and a light leak over the vintage look. */
function age(ctx: Ctx, s: Scene, t: number, moving: boolean) {
  if (s.look !== "vintage") return;
  const { w, h } = s;
  if (!grain) {
    const [c, x] = canvas(256, 256);
    const d = x.createImageData(256, 256);
    for (let i = 0; i < d.data.length; i += 4) {
      const v = Math.random() * 255;
      d.data.set([v, v, v, 255], i);
    }
    x.putImageData(d, 0, 0);
    grain = c;
  }
  ctx.save();
  const step = moving ? Math.floor(t * 12) : 1;
  ctx.globalAlpha = 0.07;
  ctx.globalCompositeOperation = "overlay";
  const tile = 512;
  const ox = ((random(step) + 1) / 2) * tile;
  const oy = ((random(step + 50) + 1) / 2) * tile;
  for (let y = -oy; y < h; y += tile) for (let x = -ox; x < w; x += tile) ctx.drawImage(grain, x, y, tile, tile);
  ctx.globalAlpha = 1;
  ctx.globalCompositeOperation = "source-over";
  const dark = ctx.createRadialGradient(w / 2, h / 2, Math.min(w, h) * 0.45, w / 2, h / 2, Math.hypot(w, h) * 0.58);
  dark.addColorStop(0, "rgba(30, 14, 4, 0)");
  dark.addColorStop(1, "rgba(30, 14, 4, 0.45)");
  ctx.fillStyle = dark;
  ctx.fillRect(0, 0, w, h);
  ctx.globalCompositeOperation = "screen";
  const sway = moving ? Math.sin(t * 0.7) : 0.4;
  const lx = w * (0.95 + sway * 0.12);
  const leak = ctx.createRadialGradient(lx, h * 0.18, 0, lx, h * 0.18, Math.max(w, h) * 0.55);
  leak.addColorStop(0, `rgba(255, 140, 50, ${0.32 + sway * 0.12})`);
  leak.addColorStop(1, "rgba(255, 80, 20, 0)");
  ctx.fillStyle = leak;
  ctx.fillRect(0, 0, w, h);
  ctx.restore();
}

// ------------------------------------------------------------------- cards ---

/** A photo print with a white edge, centered on 0, 0. */
function card(ctx: Ctx, p: Loaded, w: number, ratio: number, o: { kind: "polaroid" | "tape"; caption: string; seed: number; lift: number }) {
  const edge = w * (o.kind === "polaroid" ? 0.055 : 0.035);
  const foot = o.kind === "polaroid" ? w * 0.19 : edge;
  const ph = (w - 2 * edge) / ratio;
  const h = ph + edge + foot;
  ctx.save();
  ctx.translate(-w / 2, -h / 2);
  shadow(ctx, 18 + o.lift * 50, 8 + o.lift * 40, 0.42 - o.lift * 0.15);
  ctx.fillStyle = "#fdfbf6";
  ctx.fillRect(0, 0, w, h);
  noShadow(ctx);
  drawCover(ctx, p, { x: edge, y: edge, w: w - 2 * edge, h: ph });
  if (o.kind === "polaroid" && o.caption) {
    write(ctx, o.caption, w / 2, edge + ph + foot * 0.22, { size: foot * 0.42, width: w * 0.86, font: HAND, color: "#4a4038" });
  }
  if (o.kind === "tape") {
    ctx.translate(w / 2 + random(o.seed) * w * 0.12, 0);
    ctx.rotate(random(o.seed + 4) * 0.12);
    ctx.fillStyle = "rgba(236, 214, 150, 0.78)";
    ctx.fillRect(-w * 0.15, -w * 0.045, w * 0.3, w * 0.09);
  }
  ctx.restore();
}

const cardHeight = (w: number, ratio: number, kind: "polaroid" | "tape") => {
  const edge = w * (kind === "polaroid" ? 0.055 : 0.035);
  return (w - 2 * edge) / ratio + edge + (kind === "polaroid" ? w * 0.19 : edge);
};

/** Prints keep their shape, but not a panorama's. */
const printRatio = (p: Loaded) => clamp(p.ratio, 0.75, 1.4);

interface Pose {
  x: number;
  y: number;
  w: number;
  turn: number;
}

/** Room for the photos and for the title above them. Phones cover the top and bottom
 * of a story with buttons, so nothing important goes there. */
function space(s: Scene): { title: number; box: Rect } {
  const tall = s.h / s.w > 1.6;
  const top = s.h * (tall ? 0.11 : 0.05);
  const bottom = s.h * (tall ? 0.12 : 0.04);
  const head = s.title || s.subtitle ? Math.min(s.w, s.h) * 0.2 : 0;
  const side = s.w * 0.045;
  return { title: top, box: { x: side, y: top + head, w: s.w - 2 * side, h: s.h - top - bottom - head } };
}

function heading(ctx: Ctx, s: Scene, y: number, color: string, font: string, alpha = 1) {
  const u = Math.min(s.w, s.h);
  ctx.save();
  ctx.globalAlpha *= alpha;
  const used = write(ctx, s.title, s.w / 2, y, { size: u * 0.078, width: s.w * 0.88, font, color, weight: "700", lines: 2 });
  write(ctx, s.subtitle, s.w / 2, y + used + u * 0.008, { size: u * 0.036, width: s.w * 0.88, font, color });
  ctx.restore();
}

function poses(s: Scene, kind: "polaroid" | "tape"): Pose[] {
  const { box } = space(s);
  const whole = s.photos.map((p) => 100 / cardHeight(100, printRatio(p), kind));
  return arrange(whole, box, 0).map((r, i) => {
    const fit = contain(whole[i], r);
    const alone = s.photos.length === 1;
    return {
      x: fit.x + fit.w / 2,
      y: fit.y + fit.h / 2,
      w: fit.w * (alone ? 0.9 : 0.95),
      turn: random(i + 2) * (alone ? 0.03 : 0.075),
    };
  });
}

const caption = (s: Scene, p: Loaded) => (s.dates && p.date ? monthYear(p.date) : "");

function prints(ctx: Ctx, s: Scene, kind: "polaroid" | "tape", at: (i: number) => (Pose & { lift: number; alpha: number }) | null) {
  s.photos.forEach((p, i) => {
    const pose = at(i);
    if (!pose || pose.alpha <= 0) return;
    ctx.save();
    ctx.globalAlpha = pose.alpha;
    ctx.translate(pose.x, pose.y);
    ctx.rotate(pose.turn);
    card(ctx, p, pose.w, printRatio(p), { kind, caption: caption(s, p), seed: i, lift: pose.lift });
    ctx.restore();
  });
}

// ----------------------------------------------------------------- picture ---

/** Draws the whole memory as one picture. */
export function drawPicture(ctx: Ctx, s: Scene) {
  ctx.imageSmoothingQuality = "high";
  if (s.style === "classic") {
    backdrop(ctx, s, "white");
    const edge = Math.min(s.w, s.h) * 0.03;
    const u = Math.min(s.w, s.h);
    const foot = s.title || s.subtitle ? u * 0.19 : edge;
    const tall = s.h / s.w > 1.6;
    const lift = tall ? s.h * 0.05 : 0;
    const box = { x: edge, y: edge + lift, w: s.w - 2 * edge, h: s.h - edge - foot - 2 * lift };
    if (s.photos.length === 1 && !fills(s.photos[0], box.w / box.h)) {
      const fit = contain(s.photos[0].ratio, box);
      drawCover(ctx, s.photos[0], fit);
      heading(ctx, s, Math.min(fit.y + fit.h + u * 0.035, box.y + box.h + u * 0.025), "#2b2622", SERIF);
    } else {
      arrange(s.photos.map((p) => clamp(p.ratio, 0.6, 1.8)), box, edge * 0.5).forEach((r, i) => drawCover(ctx, s.photos[i], r));
      heading(ctx, s, box.y + box.h + u * 0.025, "#2b2622", SERIF);
    }
  } else if (s.style === "film") {
    filmSheet(ctx, s);
  } else {
    const kind = s.style === "polaroid" ? "polaroid" : "tape";
    backdrop(ctx, s, kind === "polaroid" ? "table" : "paper");
    heading(ctx, s, space(s).title, kind === "polaroid" ? "#fff6e6" : "#4a3a28", HAND);
    const all = poses(s, kind);
    prints(ctx, s, kind, (i) => ({ ...all[i], lift: 0, alpha: 1 }));
  }
  age(ctx, s, 0, false);
  mark(ctx, s);
}

/** Holes along both long sides of a strip. */
function holes(ctx: Ctx, r: Rect, upright: boolean, shift: number) {
  const across = upright ? r.w : r.h;
  const along = upright ? r.h : r.w;
  const size = across * 0.05;
  const every = size * 2.1;
  ctx.fillStyle = "#e9e1d2";
  for (let d = -(((shift % every) + every) % every); d < along + every; d += every) {
    for (const side of [across * 0.022, across - across * 0.022 - size]) {
      const [x, y, w, h] = upright ? [r.x + side, r.y + d, size, size * 1.25] : [r.x + d, r.y + side, size * 1.25, size];
      ctx.beginPath();
      ctx.roundRect(x, y, w, h, size * 0.22);
      ctx.fill();
    }
  }
}

function filmSheet(ctx: Ctx, s: Scene) {
  backdrop(ctx, s, "film");
  heading(ctx, s, space(s).title, "#f4e6c8", SERIF);
  const { box } = space(s);
  const n = s.photos.length;
  // The number of columns that leaves the least room unused.
  let best = { columns: 1, fw: 0, rows: n };
  for (let columns = 1; columns <= Math.min(n, 5); columns++) {
    const rows = Math.ceil(n / columns);
    const fw = Math.min((box.w / columns) * 0.95, ((box.h / rows) * 0.95) / 0.66);
    if (fw > best.fw) best = { columns, fw, rows };
  }
  const { columns, fw, rows } = best;
  const cw = fw / 0.95;
  const rh = cw * 0.66;
  const left = box.x + (box.w - cw * columns) / 2;
  const top = box.y + (box.h - rh * rows) / 2;
  for (let c = 0; c < columns; c++) {
    const used = Math.ceil((n - c) / columns);
    const strip = { x: left + c * cw + cw * 0.02, y: top, w: cw * 0.96, h: rh * used };
    ctx.save();
    ctx.beginPath();
    ctx.rect(strip.x, strip.y, strip.w, strip.h);
    ctx.clip();
    ctx.fillStyle = "#060504";
    ctx.fillRect(strip.x, strip.y, strip.w, strip.h);
    holes(ctx, strip, true, 0);
    ctx.restore();
    for (let r = 0; r < used; r++) {
      const p = s.photos[r * columns + c];
      const frame = { x: strip.x + strip.w * 0.1, y: strip.y + r * rh + rh * 0.04, w: strip.w * 0.8, h: rh * 0.92 };
      frameOf(ctx, s, p, frame);
    }
  }
}

/** The small "Created by TidyAI" in the corner of everything made here. */
function mark(ctx: Ctx, s: Scene) {
  const u = Math.min(s.w, s.h);
  const size = u * 0.023;
  const text = "Created by TidyAI";
  ctx.save();
  ctx.font = `600 ${size}px "Segoe UI", system-ui, -apple-system, sans-serif`;
  const h = size * 1.9;
  const w = ctx.measureText(text).width + size * 1.5;
  const x = s.w - w - u * 0.018;
  const y = s.h - h - u * 0.018;
  // A dark label, so it can be read on light and dark photos.
  ctx.fillStyle = "rgba(0, 0, 0, 0.5)";
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, h / 2);
  ctx.fill();
  ctx.fillStyle = "rgba(255, 255, 255, 0.95)";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(text, x + w / 2, y + h * 0.52);
  ctx.restore();
}

/** One frame of film: the photo, and its date like an old camera prints it. */
function frameOf(ctx: Ctx, s: Scene, p: Loaded, r: Rect, zoom = 1) {
  if (fills(p, r.w / r.h)) drawCover(ctx, p, r, zoom);
  else {
    ctx.save();
    ctx.beginPath();
    ctx.rect(r.x, r.y, r.w, r.h);
    ctx.clip();
    background(ctx, p, r);
    drawCover(ctx, p, contain(p.ratio, r));
    ctx.restore();
  }
  if (s.dates && p.date) {
    const size = r.h * 0.065;
    ctx.font = `700 ${size}px ui-monospace, Consolas, Menlo, monospace`;
    ctx.textAlign = "right";
    ctx.textBaseline = "bottom";
    ctx.fillStyle = "rgba(0, 0, 0, 0.45)";
    const text = `'${p.date.slice(2, 4)} ${Number(p.date.slice(5, 7))} ${Number(p.date.slice(8))}`;
    ctx.fillText(text, r.x + r.w - size * 0.75, r.y + r.h - size * 0.55);
    ctx.fillStyle = "#ff9d3c";
    ctx.fillText(text, r.x + r.w - size * 0.8, r.y + r.h - size * 0.6);
  }
}

/** The photo itself, very soft and darker, behind a photo of another shape. */
function background(ctx: Ctx, p: Loaded, r: Rect) {
  const s = p.soft;
  const ratio = r.w / r.h;
  const w = Math.min(s.width, s.height * ratio);
  const h = w / ratio;
  ctx.drawImage(s, (s.width - w) / 2, (s.height - h) / 2, w, h, r.x, r.y, r.w, r.h);
  ctx.fillStyle = "rgba(18, 12, 8, 0.42)";
  ctx.fillRect(r.x, r.y, r.w, r.h);
}

// ------------------------------------------------------------------- video ---

export const FPS = 30;

/** Seconds each photo has for itself. Short enough for a status, long enough to see it. */
const each = (s: Scene) => clamp(26 / s.photos.length, 1.9, 3.4);
/** At the end everything stays in view. */
const HOLD = 3;

export function duration(s: Scene): number {
  const n = s.photos.length;
  if (s.style === "classic") return n === 1 ? 7 : n * each(s) + 1;
  return (n === 1 ? 4 : n * each(s)) + (s.style === "film" ? 1 : HOLD);
}

/** Draws the video at `t` seconds. */
export function drawFrame(ctx: Ctx, s: Scene, t: number) {
  ctx.imageSmoothingQuality = "high";
  if (s.style === "classic") slides(ctx, s, t);
  else if (s.style === "film") reel(ctx, s, t);
  else pile(ctx, s, t);
  age(ctx, s, t, true);
  mark(ctx, s);
  // Fades in from black and out to it.
  const dark = 1 - Math.min(smooth(t / 0.5), smooth((duration(s) - t) / 0.6));
  if (dark > 0.002) {
    ctx.fillStyle = `rgba(0, 0, 0, ${dark})`;
    ctx.fillRect(0, 0, s.w, s.h);
  }
}

/** Slow moves over each photo, with soft changes. */
function slides(ctx: Ctx, s: Scene, t: number) {
  const n = s.photos.length;
  const time = n === 1 ? duration(s) : each(s);
  const fade = 0.8;
  const now = Math.min(n - 1, Math.floor(t / time));
  const full = { x: 0, y: 0, w: s.w, h: s.h };
  ctx.fillStyle = "#000";
  ctx.fillRect(0, 0, s.w, s.h);
  for (const i of [now - 1, now]) {
    if (i < 0) continue;
    const since = t - i * time;
    const alpha = i === now && i > 0 ? smooth(since / fade) : 1;
    if (i === now - 1 && since > time + fade) continue;
    const life = clamp(since / (time + fade));
    const zoom = i % 2 === 0 ? mix(1, 1.13, life) : mix(1.13, 1, life);
    const p = s.photos[i];
    ctx.save();
    ctx.globalAlpha = alpha;
    if (fills(p, s.w / s.h)) drawCover(ctx, p, full, zoom);
    else {
      background(ctx, p, full);
      const fit = contain(p.ratio, { x: 0, y: s.h * 0.06, w: s.w, h: s.h * 0.88 });
      const grow = zoom - 0.06;
      const w = fit.w * grow;
      const h = fit.h * grow;
      shadow(ctx, 40, 12, 0.45);
      drawCover(ctx, p, { x: s.w / 2 - w / 2, y: s.h / 2 - h / 2, w, h });
    }
    ctx.restore();
  }
  const words = Math.min(smooth((t - 0.4) / 0.8), smooth(((n === 1 ? time : Math.max(time, 3.2)) - t) / 0.6));
  const u = Math.min(s.w, s.h);
  const low = s.h * (s.h / s.w > 1.6 ? 0.7 : 0.72);
  if (words > 0 && (s.title || s.subtitle)) {
    ctx.save();
    ctx.globalAlpha = words;
    const shade = ctx.createLinearGradient(0, low - s.h * 0.16, 0, s.h);
    shade.addColorStop(0, "rgba(0, 0, 0, 0)");
    shade.addColorStop(0.5, "rgba(0, 0, 0, 0.5)");
    shade.addColorStop(1, "rgba(0, 0, 0, 0.6)");
    ctx.fillStyle = shade;
    ctx.fillRect(0, low - s.h * 0.16, s.w, s.h);
    heading(ctx, s, low + (1 - smooth((t - 0.4) / 0.8)) * u * 0.03, "#fff", SERIF);
    ctx.restore();
  } else if (s.dates) {
    const p = s.photos[now];
    const since = t - now * time;
    if (p.date) {
      ctx.save();
      ctx.globalAlpha = smooth(since / 0.5);
      shadow(ctx, 12, 2, 0.8);
      write(ctx, monthYear(p.date), s.w / 2, s.h * 0.82, { size: u * 0.042, width: s.w * 0.8, font: SERIF, color: "#fff" });
      ctx.restore();
    }
  }
}

/** Prints land one after the other. At the end they spread out, so all are in view. */
function pile(ctx: Ctx, s: Scene, t: number) {
  const kind = s.style === "polaroid" ? "polaroid" : "tape";
  backdrop(ctx, s, kind === "polaroid" ? "table" : "paper");
  const n = s.photos.length;
  const time = n === 1 ? 4 : each(s);
  const all = poses(s, kind);
  const { box, title } = space(s);
  heading(ctx, s, title, kind === "polaroid" ? "#fff6e6" : "#4a3a28", HAND, smooth((t - 0.2) / 0.8));
  const middle = { x: box.x + box.w / 2, y: box.y + box.h / 2 };
  const spread = n * time;
  prints(ctx, s, kind, (i) => {
    const since = t - 0.3 - i * time * 0.96;
    if (since < 0) return null;
    const p = s.photos[i];
    const whole = 100 / cardHeight(100, printRatio(p), kind);
    const large = contain(whole, inset(box, Math.min(box.w, box.h) * 0.03));
    const turn = random(i + 11) * 0.08;
    const drop = land(since / 0.55);
    const shown: Pose = {
      x: middle.x + random(i + 21) * box.w * 0.025,
      y: middle.y + random(i + 31) * box.h * 0.02,
      w: large.w * 0.94,
      turn,
    };
    const start: Pose = { x: shown.x + random(i + 41) * s.w * 0.25, y: shown.y + s.h * 0.25, w: shown.w * 1.45, turn: turn + random(i + 51) * 0.5 };
    // Taped photos go to their place right away; the pile waits for the end.
    const leave = kind === "tape" ? i * time * 0.96 + 0.3 + time * 0.62 : spread - 0.2 + i * 0.05;
    const go = n === 1 ? 0 : smooth((t - leave) / (kind === "tape" ? 0.6 : 0.8));
    const between = (a: Pose, b: Pose, k: number): Pose => ({ x: mix(a.x, b.x, k), y: mix(a.y, b.y, k), w: mix(a.w, b.w, k), turn: mix(a.turn, b.turn, k) });
    const rest = between(shown, all[i], go);
    const settle = drop < 1 || since < 0.55 ? between(start, rest, drop) : rest;
    // Never quite still, so a photo doesn't look frozen.
    const breathe = go < 1 ? 1 + 0.012 * since * (1 - go) : 1;
    return { ...settle, w: settle.w * breathe, lift: Math.max(1 - drop, Math.sin(go * Math.PI) * 0.4, 0), alpha: smooth(since / 0.2) };
  });
}

/** A strip of film that moves on from photo to photo. */
function reel(ctx: Ctx, s: Scene, t: number) {
  backdrop(ctx, s, "film");
  const n = s.photos.length;
  const upright = s.h >= s.w;
  const { title } = space(s);
  const time = n === 1 ? 5 : each(s);
  const i = Math.min(n - 1, Math.floor(t / time));
  const move = i < n - 1 ? smooth((t - i * time - (time - 0.6)) / 0.6) : 0;
  const at = i + move;
  // The strip shakes a little in the projector, more while it moves.
  const shake = (0.6 + move * (1 - move) * 14) * (s.w / 1080);
  const jx = random(Math.floor(t * 15)) * shake;
  const jy = random(Math.floor(t * 15) + 99) * shake;
  const across = upright ? s.w * 0.94 : s.h * 0.76;
  const frameLong = upright ? Math.min(across * 0.8 * 1.25, s.h * 0.62) : across * 0.8 * 1.4;
  const pitch = frameLong * 1.05;
  const strip = upright ? { x: (s.w - across) / 2 + jx, y: 0, w: across, h: s.h } : { x: 0, y: s.h * (s.title || s.subtitle ? 0.2 : 0.12) + jy, w: s.w, h: across };
  ctx.fillStyle = "#050403";
  ctx.fillRect(strip.x, strip.y, strip.w, strip.h);
  holes(ctx, strip, upright, at * pitch);
  const center = upright ? s.h * 0.54 : s.w / 2;
  s.photos.forEach((p, k) => {
    const d = center + (k - at) * pitch - frameLong / 2;
    if (d > (upright ? s.h : s.w) || d + frameLong < 0) return;
    const frame = upright
      ? { x: strip.x + strip.w * 0.1, y: d + jy, w: strip.w * 0.8, h: frameLong }
      : { x: d + jx, y: strip.y + strip.h * 0.1, w: frameLong, h: strip.h * 0.8 };
    const life = clamp((t - (k - 0.3) * time) / (time * 1.6));
    frameOf(ctx, s, p, frame, mix(1, 1.08, life));
  });
  // Light of an old projector.
  ctx.fillStyle = `rgba(255, 236, 200, ${0.02 + (random(Math.floor(t * 18)) + 1) * 0.018})`;
  ctx.fillRect(0, 0, s.w, s.h);
  if (s.title || s.subtitle) {
    const show = smooth((t - 0.3) / 0.6);
    ctx.save();
    ctx.globalAlpha = show;
    // Upright, the strip runs under the title.
    if (upright) {
      const shade = ctx.createLinearGradient(0, 0, 0, title + s.h * 0.2);
      shade.addColorStop(0, "rgba(8, 6, 5, 0.95)");
      shade.addColorStop(0.7, "rgba(8, 6, 5, 0.75)");
      shade.addColorStop(1, "rgba(8, 6, 5, 0)");
      ctx.fillStyle = shade;
      ctx.fillRect(0, 0, s.w, title + s.h * 0.2);
    }
    heading(ctx, s, title, "#f4e6c8", SERIF);
    ctx.restore();
  }
}

// ------------------------------------------------------------------- files ---

export function newCanvas(s: Scene): [HTMLCanvasElement, Ctx] {
  return canvas(s.w, s.h);
}

export async function makePicture(s: Scene): Promise<Uint8Array> {
  const [c, ctx] = newCanvas(s);
  drawPicture(ctx, s);
  const blob = await new Promise<Blob | null>((done) => c.toBlob(done, "image/jpeg", 0.93));
  if (!blob) throw new Error("This picture couldn’t be made.");
  return new Uint8Array(await blob.arrayBuffer());
}

/** WhatsApp has long refused videos over 16 MB, so they stay below that. */
const MOST_BYTES = 14.5e6;
const SOUND = { numberOfChannels: 2, sampleRate: 48000, bitrate: 128_000 };

const soundCodec = (kind: VideoKind) => (kind.extension === "mp4" ? "aac" : "opus");

/** Whether this computer can put music in this kind of video. */
export const canAddMusic = (kind: VideoKind) => canEncodeAudio(soundCodec(kind), SOUND);

/** The start of a song, as long as the video, with a soft end. */
async function fit(music: AudioBuffer, seconds: number): Promise<AudioBuffer> {
  const ctx = new OfflineAudioContext(2, Math.ceil(seconds * SOUND.sampleRate), SOUND.sampleRate);
  const source = ctx.createBufferSource();
  source.buffer = music;
  source.loop = true;
  connectWithFade(ctx, source, ctx.createGain(), seconds);
  source.start();
  return ctx.startRendering();
}

/** Lets the window draw and react, also when it is in the background, where timers are slow. */
const breathe = () =>
  new Promise<void>((go) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      go();
    };
    port2.postMessage(null);
  });

/** Makes the video. Returns null if it was stopped. */
export async function makeVideo(
  s: Scene,
  kind: VideoKind,
  music: AudioBuffer | null,
  onProgress: (part: number) => void,
  stop: AbortSignal,
): Promise<Uint8Array | null> {
  const seconds = duration(s);
  const [c, ctx] = newCanvas(s);
  const target = new BufferTarget();
  const output = new Output({ format: kind.format(), target });
  const bitrate = Math.round(Math.min(6e6, (MOST_BYTES * 8) / seconds - SOUND.bitrate));
  const video = new CanvasSource(c, { codec: kind.codec, bitrate, keyFrameInterval: 2 });
  output.addVideoTrack(video, { frameRate: FPS });
  const audio = music && new AudioBufferSource({ codec: soundCodec(kind), bitrate: SOUND.bitrate });
  if (audio) output.addAudioTrack(audio);
  try {
    await output.start();
    if (audio) {
      await audio.add(await fit(music, seconds));
      audio.close();
    }
    const frames = Math.round(seconds * FPS);
    for (let i = 0; i < frames; i++) {
      if (stop.aborted) {
        await output.cancel();
        return null;
      }
      drawFrame(ctx, s, i / FPS);
      await video.add(i / FPS, 1 / FPS);
      if (i % 4 === 0) {
        onProgress(i / frames);
        await breathe();
      }
    }
    await output.finalize();
  } catch (err) {
    if (output.state !== "canceled" && output.state !== "finalized") await output.cancel().catch(() => {});
    throw err;
  }
  return new Uint8Array(target.buffer!);
}

/** A name that every system accepts. */
export function fileName(title: string, extension: string): string {
  const clean = title
    .replace(/[\\/:*?"<>|\p{Cc}]/gu, " ")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/^\.+|[. ]+$/g, "")
    .slice(0, 80)
    .trim();
  return `${clean || "Memory"}.${extension}`;
}
