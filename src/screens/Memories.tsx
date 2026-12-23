import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import { Icon } from "../components/Icon";
import { Thumb } from "../components/Thumb";
import { ProgressBar } from "../components/ui";
import { MadeFile, saveMade, videoKind, type VideoKind } from "../lib/made";
import {
  canAddMusic,
  drawFrame,
  drawPicture,
  duration,
  fileName,
  load,
  looks,
  makePicture,
  makeVideo,
  shapes,
  styles,
  type LookName,
  type Scene,
  type Shape,
  type Style,
} from "../lib/memories";
import type { Moment } from "../lib/pictures";
import { countOf, errorText, tidy, undoProblem } from "../lib/service";

interface Props {
  folder: string;
  moments: Moment[];
  /** One memory from photos the user selected, instead of moments TidyAI found. */
  chosen: boolean;
  note: string;
  onBack: () => void;
  onHistory: () => void;
}

/** Moments to look back at, and the place to turn one into a picture or a video. */
export function Memories({ folder, moments, chosen, note, onBack, onHistory }: Props) {
  const [open, setOpen] = useState<Moment | null>(chosen ? moments[0] : null);
  if (open) return <Editor folder={folder} moment={open} onBack={chosen ? onBack : () => setOpen(null)} onHistory={onHistory} />;
  return (
    <main className="main">
      <header className="row" style={{ flexWrap: "wrap" }}>
        <div className="spacer">
          <h1 className="h1">Memories</h1>
          <p className="muted">
            {countOf(moments.length, "moment")} to look back at. {note}
          </p>
        </div>
        <button type="button" className="btn" onClick={onBack}>
          Back to pictures
        </button>
      </header>
      <ul className="moment-grid">
        {moments.map((m) => (
          <li key={`${m.title} ${m.subtitle} ${m.photos[0].path}`}>
            <button type="button" className="moment" onClick={() => setOpen(m)}>
              <span className="moment-photos" data-count={Math.min(m.photos.length, 4)}>
                {m.photos.slice(0, 4).map((p) => (
                  <Thumb key={p.path} path={p.path} max={480} />
                ))}
              </span>
              <span className="stack moment-text">
                <strong>{m.title}</strong>
                <span className="small">
                  {m.subtitle && `${m.subtitle} · `}
                  {countOf(m.photos.length, "photo")}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      <p className="small">Choose one to make a collage, a framed photo or a video. Nothing is made or shared until you say so.</p>
    </main>
  );
}

interface Saved {
  runId: string;
  path: string;
  bytes: Uint8Array;
  type: string;
  undone: boolean;
}

const calm = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
/** The preview has fewer pixels than the file. */
const PREVIEW = 0.5;

function Editor({ folder, moment, onBack, onHistory }: { folder: string; moment: Moment; onBack: () => void; onHistory: () => void }) {
  const [output, setOutput] = useState<"video" | "picture">("video");
  const [style, setStyle] = useState<Style>("polaroid");
  const [shape, setShape] = useState<Shape>("story");
  const [look, setLook] = useState<LookName>("original");
  const [title, setTitle] = useState(moment.title);
  const [subtitle, setSubtitle] = useState(moment.subtitle);
  const [dates, setDates] = useState(true);
  const [left, setLeft] = useState<Set<string>>(new Set());
  const [music, setMusic] = useState<{ name: string; sound: AudioBuffer } | null>(null);
  const [kind, setKind] = useState<VideoKind | null | undefined>(undefined);
  const [sound, setSound] = useState(false);
  const [photos, setPhotos] = useState<Scene["photos"] | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [saved, setSaved] = useState<Saved | null>(null);
  const [error, setError] = useState<string | null>(null);
  const stop = useRef<AbortController | null>(null);

  const size = shapes[shape];
  const busy = progress !== null;
  const video = output === "video";

  // Leaving the screen ends a video that is being made.
  useEffect(() => () => stop.current?.abort(), []);

  useEffect(() => {
    let live = true;
    videoKind(size.w, size.h)
      .then(async (k) => {
        const music = k !== null && (await canAddMusic(k));
        if (!live) return;
        setKind(k);
        setSound(music);
        if (!k) setOutput("picture");
      })
      .catch(() => live && setKind(null));
    return () => {
      live = false;
    };
  }, [size]);

  useEffect(() => {
    let live = true;
    Promise.all(moment.photos.filter((p) => !left.has(p.path)).map((p) => load(p, look))).then(
      (all) => live && setPhotos(all),
      () => live && setError("TidyAI couldn’t open one of these photos. Leave it out, or go back and look again."),
    );
    return () => {
      live = false;
    };
  }, [moment, left, look]);

  const scene = useMemo<Scene | null>(
    () => photos && { photos, title: title.trim(), subtitle: subtitle.trim(), dates, style, look, w: size.w, h: size.h },
    [photos, title, subtitle, dates, style, look, size],
  );

  function toggle(path: string) {
    const next = new Set(left);
    if (!next.delete(path)) next.add(path);
    if (next.size < moment.photos.length) setLeft(next);
  }

  async function pickMusic(e: ChangeEvent<HTMLInputElement>) {
    const file = e.currentTarget.files?.[0];
    e.currentTarget.value = "";
    if (!file) return;
    setError(null);
    const context = new AudioContext();
    try {
      setMusic({ name: file.name, sound: await context.decodeAudioData(await file.arrayBuffer()) });
    } catch {
      setError(`TidyAI can’t play ${file.name}. Try an MP3, M4A or WAV file.`);
    } finally {
      void context.close();
    }
  }

  async function make() {
    if (!scene || (video && !kind)) return;
    const control = new AbortController();
    stop.current = control;
    setError(null);
    setSaved(null);
    setProgress(0);
    let file: MadeFile | null = null;
    try {
      const bytes = video ? await makeVideo(scene, kind!, sound ? (music?.sound ?? null) : null, setProgress, control.signal) : await makePicture(scene);
      if (!bytes || control.signal.aborted) return;
      const extension = video ? kind!.extension : "jpg";
      file = await MadeFile.begin(folder, "Memories", fileName(scene.title || "Memory", extension));
      const chunk = 4 * 1024 * 1024;
      for (let at = 0; at < bytes.length; at += chunk) await file.write(at, bytes.slice(at, at + chunk));
      const result = await saveMade([file], video ? "Made a memory video" : "Made a memory picture", "pictures");
      file = null;
      setSaved({ runId: result.runId, path: result.files[0], bytes, type: video ? `video/${extension}` : "image/jpeg", undone: false });
    } catch (err) {
      setError(`TidyAI couldn’t make this ${output}. ${errorText(err)}`);
    } finally {
      file?.cancel().catch(() => {});
      stop.current = null;
      setProgress(null);
    }
  }

  return (
    <main className="main">
      <header className="row" style={{ flexWrap: "wrap" }}>
        <div className="spacer">
          <h1 className="h1">{moment.title || "Your memory"}</h1>
          <p className="muted">Make a video or a picture to share. Your photos stay as they are, and nothing leaves this computer until you share it.</p>
        </div>
        <button type="button" className="btn" onClick={onBack} disabled={busy}>
          Back
        </button>
      </header>
      <div className="memory">
        <Preview scene={scene} moving={video} hold={busy} />
        <div className="stack memory-options">
          <Choice label="Make a" value={output} options={{ video: "Video", picture: "Picture" }} disabled={busy} off={kind === null ? ["video"] : []} onChange={setOutput} />
          {kind === null && <p className="small">This computer has nothing that can make videos, so TidyAI makes pictures.</p>}
          <fieldset className="style-grid" disabled={busy}>
            <legend>Style</legend>
            {Object.entries(styles).map(([id, s]) => (
              <button key={id} type="button" className="style" data-style={id} aria-pressed={style === id} onClick={() => setStyle(id as Style)}>
                <strong>{s.label}</strong>
                <span className="small">{s.detail}</span>
              </button>
            ))}
          </fieldset>
          <Choice label="Shape" value={shape} options={names(shapes)} disabled={busy} onChange={setShape} note={`${size.detail}. ${size.w} × ${size.h}`} />
          <Choice label="Colors" value={look} options={looks} disabled={busy} onChange={setLook} />
          <div className="row memory-text">
            <label className="field spacer">
              Title
              <input value={title} maxLength={60} disabled={busy} onChange={(e) => setTitle(e.currentTarget.value)} />
            </label>
            <label className="field spacer">
              Second line
              <input value={subtitle} maxLength={60} disabled={busy} onChange={(e) => setSubtitle(e.currentTarget.value)} />
            </label>
          </div>
          <label className="choice">
            <input type="checkbox" checked={dates} disabled={busy} onChange={(e) => setDates(e.currentTarget.checked)} />
            Show when each photo was taken
          </label>
          {moment.photos.length > 1 && (
            <fieldset className="memory-photos" disabled={busy}>
              <legend>
                Photos <span className="small">{countOf(moment.photos.length - left.size, "photo")} of {moment.photos.length}</span>
              </legend>
              {moment.photos.map((p) => (
                <button key={p.path} type="button" className="memory-photo" aria-pressed={!left.has(p.path)} aria-label={p.name} title={p.name} onClick={() => toggle(p.path)}>
                  <Thumb path={p.path} />
                </button>
              ))}
            </fieldset>
          )}
          {video && sound && (
            <div className="stack" style={{ gap: 6 }}>
              <div className="row" style={{ flexWrap: "wrap" }}>
                <label className="btn btn-sm file-btn" aria-disabled={busy}>
                  {music ? "Change music…" : "Add music…"}
                  <input type="file" accept="audio/*" disabled={busy} onChange={(e) => void pickMusic(e)} />
                </label>
                {music && (
                  <>
                    <span className="small truncate spacer">{music.name}</span>
                    <button type="button" className="link-btn" disabled={busy} onClick={() => setMusic(null)}>
                      Remove
                    </button>
                  </>
                )}
              </div>
              <p className="small">Choose a song on this computer. Social media can mute or block songs you don’t have the rights to. The preview has no sound.</p>
            </div>
          )}
          {video && kind && !kind.playsEverywhere && (
            <p className="small warn">This computer can only make WebM videos. WhatsApp and some phones may not accept them. A picture works everywhere.</p>
          )}
          {error && (
            <p className="error-text" role="alert">
              {error}
            </p>
          )}
          {busy ? (
            <div className="card stack" style={{ gap: 10 }} role="status">
              <div className="row">
                <strong className="spacer">Making your {output}…</strong>
                {video && (
                  <button type="button" className="btn btn-sm" onClick={() => stop.current?.abort()}>
                    Stop
                  </button>
                )}
              </div>
              <ProgressBar value={Math.round(progress * 100)} label={`Making your ${output}`} />
            </div>
          ) : (
            <button type="button" className="btn btn-lg btn-primary" disabled={!scene || (video && !kind)} onClick={() => void make()}>
              Save {output}
              {video && scene && ` (${Math.round(duration(scene))} seconds)`}
            </button>
          )}
          {saved && <SavedCard saved={saved} video={video} onUndone={() => setSaved({ ...saved, undone: true })} onHistory={onHistory} />}
        </div>
      </div>
    </main>
  );
}

function names<K extends string>(from: Record<K, { label: string }>): Record<K, string> {
  return Object.fromEntries(Object.entries<{ label: string }>(from).map(([k, v]) => [k, v.label])) as Record<K, string>;
}

interface ChoiceProps<K extends string> {
  label: string;
  value: K;
  options: Record<K, string>;
  disabled: boolean;
  off?: K[];
  note?: string;
  onChange: (value: K) => void;
}

function Choice<K extends string>({ label, value, options, disabled, off = [], note, onChange }: ChoiceProps<K>) {
  return (
    <div className="stack" style={{ gap: 6 }}>
      <span className="field-label">{label}</span>
      <div className="row" style={{ flexWrap: "wrap" }}>
        <div className="tabs" role="group" aria-label={label}>
          {(Object.keys(options) as K[]).map((id) => (
            <button key={id} type="button" aria-pressed={value === id} disabled={disabled || off.includes(id)} onClick={() => onChange(id)}>
              {options[id]}
            </button>
          ))}
        </div>
        {note && <span className="small">{note}</span>}
      </div>
    </div>
  );
}

/** Shows exactly what will be saved, with fewer pixels. */
function Preview({ scene, moving, hold }: { scene: Scene | null; moving: boolean; hold: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const time = useRef(0);
  const [playing, setPlaying] = useState(!calm());
  const [shown, setShown] = useState(0);
  const total = scene ? duration(scene) : 1;

  useEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    if (!scene || !ctx) return;
    canvas.current!.width = scene.w * PREVIEW;
    canvas.current!.height = scene.h * PREVIEW;
    ctx.scale(PREVIEW, PREVIEW);
    if (!moving) return drawPicture(ctx, scene);
    const end = duration(scene);
    // Standing still, the end shows the most: every photo is in view.
    if (time.current > end || (!playing && time.current === 0)) time.current = playing ? 0 : end * 0.93;
    if (!playing || hold) {
      setShown(time.current);
      return drawFrame(ctx, scene, time.current);
    }
    let last = performance.now();
    let id = requestAnimationFrame(function next(now) {
      time.current = (time.current + Math.min(0.1, (now - last) / 1000)) % end;
      last = now;
      drawFrame(ctx, scene, time.current);
      setShown(time.current);
      id = requestAnimationFrame(next);
    });
    return () => cancelAnimationFrame(id);
  }, [scene, moving, playing, hold]);

  function seek(t: number) {
    setPlaying(false);
    time.current = t;
    setShown(t);
    const ctx = canvas.current?.getContext("2d");
    if (ctx && scene) drawFrame(ctx, scene, t);
  }

  return (
    <div className="stack memory-preview">
      <canvas ref={canvas} role="img" aria-label="Preview" style={{ aspectRatio: scene ? `${scene.w} / ${scene.h}` : "9 / 16" }} />
      {moving && scene && (
        <div className="row">
          <button type="button" className="btn btn-sm" aria-label={playing ? "Pause" : "Play"} disabled={hold} onClick={() => setPlaying(!playing)}>
            <Icon name={playing ? "pause" : "play"} />
          </button>
          <input
            type="range"
            className="spacer"
            aria-label="Position in the video"
            min={0}
            max={total}
            step={0.05}
            value={shown}
            disabled={hold}
            onChange={(e) => seek(Number(e.currentTarget.value))}
          />
        </div>
      )}
    </div>
  );
}

function SavedCard({ saved, video, onUndone, onHistory }: { saved: Saved; video: boolean; onUndone: () => void; onHistory: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const [undoing, setUndoing] = useState(false);
  const file = useMemo(() => new File([saved.bytes as BlobPart], saved.path.split(/[\\/]/).pop()!, { type: saved.type }), [saved]);
  const canShare = navigator.canShare?.({ files: [file] }) ?? false;

  async function undo() {
    setUndoing(true);
    setError(null);
    try {
      const problem = undoProblem(await tidy.undoRun(saved.runId));
      if (problem) setError(problem);
      else onUndone();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setUndoing(false);
    }
  }

  function share() {
    navigator.share({ files: [file] }).catch((err: Error) => {
      // Closing the share window isn't a problem.
      if (err.name !== "AbortError") setError("Sharing didn’t work. Open the folder and drag the file into a chat instead.");
    });
  }

  return (
    <section className="card stack" style={{ gap: 12 }} aria-label="Saved">
      <div className="stack" style={{ gap: 4 }} role="status">
        <strong>{saved.undone ? "Undone. The file was removed." : `Saved: ${file.name}`}</strong>
        {!saved.undone && <span className="small">In “TidyAI copies”, “Memories”. To send it on WhatsApp, open the folder and drag the {video ? "video" : "picture"} into a chat.</span>}
      </div>
      {!saved.undone && (
        <div className="row" style={{ flexWrap: "wrap" }}>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => void revealItemInDir(saved.path).catch(() => setError("The folder couldn’t be opened."))}>
            <Icon name="folder" />
            Open folder
          </button>
          {canShare && (
            <button type="button" className="btn btn-sm" onClick={share}>
              <Icon name="send" />
              Share…
            </button>
          )}
          <button type="button" className="btn btn-sm" disabled={undoing} onClick={() => void undo()}>
            <Icon name="undo" />
            Undo
          </button>
          <button type="button" className="link-btn" onClick={onHistory}>
            View in History
          </button>
        </div>
      )}
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
