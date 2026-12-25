import { useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import { Icon } from "../components/Icon";
import { MadeTile, shareAction } from "../components/MadeTile";
import { Thumb } from "../components/Thumb";
import { ProgressBar } from "../components/ui";
import { album, type Kept, type Setup } from "../lib/album";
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
import { decode, loadTrack, play, tracks, type TrackId } from "../lib/music";
import type { Moment } from "../lib/pictures";
import { showFiles, showLabel } from "../lib/reveal";
import { errorText, tidy, undoProblem } from "../lib/service";

interface Saved {
  runId: string;
  path: string;
  undone: boolean;
}

const calm = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
/** The preview has fewer pixels than the file. */
const PREVIEW = 0.5;

interface Props {
  folder: string;
  moment: Moment;
  /** The memory as TidyAI keeps it. Photos the user just selected aren't kept until something is made. */
  kept: Kept | null;
  onBack: () => void;
  onHistory: () => void;
}

/** "own" is a file from this computer. */
interface Music {
  id: TrackId | "own";
  name: string;
  sound: AudioBuffer;
}

/** The value if it is one of the options. A newer version may have had others. */
const one = <K extends string>(options: Record<K, unknown>, value: string | null | undefined, other: K): K => (value && value in options ? (value as K) : other);

/** Turns a moment into a picture or a video, with a preview that shows the result. */
export function MemoryEditor({ folder, moment, kept, onBack, onHistory }: Props) {
  const before = kept?.setup;
  const [output, setOutput] = useState<"video" | "picture">(before?.output === "picture" ? "picture" : "video");
  const [style, setStyle] = useState<Style>(one(styles, before?.style, "polaroid"));
  const [shape, setShape] = useState<Shape>(one(shapes, before?.shape, "story"));
  const [look, setLook] = useState<LookName>(one(looks, before?.look, "original"));
  const [title, setTitle] = useState(before?.title ?? moment.title);
  const [subtitle, setSubtitle] = useState(before?.subtitle ?? moment.subtitle);
  const [dates, setDates] = useState(before?.dates ?? true);
  const [left, setLeft] = useState<Set<string>>(() => {
    const gone = new Set(moment.photos.map((p) => p.path).filter((p) => before?.left?.includes(p)));
    return gone.size < moment.photos.length ? gone : new Set();
  });
  const [music, setMusic] = useState<Music | null>(null);
  /** The one that is loading or playing. */
  const [track, setTrack] = useState<Music["id"] | null>(null);
  const id = useRef(kept?.id ?? null);
  const [kind, setKind] = useState<VideoKind | null | undefined>(undefined);
  const [sound, setSound] = useState(false);
  const [photos, setPhotos] = useState<Scene["photos"] | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [saved, setSaved] = useState<Saved | null>(null);
  const [error, setError] = useState<string | null>(null);
  const stop = useRef<AbortController | null>(null);

  // Only the last choice counts when someone tries a few quickly.
  const wanted = useRef<Music["id"] | null>(null);
  async function pickTrack(id: TrackId | null) {
    wanted.current = id;
    setTrack(id);
    if (!id) return setMusic(null);
    try {
      const sound = await loadTrack(id);
      if (wanted.current === id) setMusic({ id, name: tracks[id].label, sound });
    } catch (err) {
      if (wanted.current !== id) return;
      setTrack(null);
      setMusic(null);
      setError(`This tune couldn’t be opened. ${errorText(err)}`);
    }
  }
  useEffect(() => {
    if (before?.music && before.music in tracks) void pickTrack(before.music);
    // Only when the memory opens.
  }, []);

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
    try {
      const sound = await decode(await file.arrayBuffer());
      wanted.current = "own";
      setTrack("own");
      setMusic({ id: "own", name: file.name, sound });
    } catch {
      setError(`TidyAI can’t play ${file.name}. Try an MP3, M4A or WAV file.`);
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
      setSaved({ runId: result.runId, path: result.files[0], undone: false });
      await remember(result.files[0]);
    } catch (err) {
      setError(`TidyAI couldn’t make this ${output}. ${errorText(err)}`);
    } finally {
      file?.cancel().catch(() => {});
      stop.current = null;
      setProgress(null);
    }
  }

  /** Keeps the memory with what was just made, so it is easy to find again. */
  async function remember(path: string) {
    const setup: Setup = { output, style, shape, look, title, subtitle, dates, left: [...left], music: music && music.id !== "own" ? music.id : null };
    try {
      id.current ??= (await album.keep(folder, [{ ...moment, title: title.trim() || "Photos you chose", subtitle: subtitle.trim() }], true))[0].id;
      await album.made(id.current, path, setup);
    } catch (err) {
      setError(`The file is saved, but TidyAI couldn’t add it to Memories. ${errorText(err)}`);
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
        <Preview scene={scene} moving={video} hold={busy} sound={video && sound ? (music?.sound ?? null) : null} />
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
                Photos <span className="small">{moment.photos.length - left.size} of {moment.photos.length}</span>
              </legend>
              {moment.photos.map((p) => (
                <button key={p.path} type="button" className="memory-photo" aria-pressed={!left.has(p.path)} aria-label={p.name} title={p.name} onClick={() => toggle(p.path)}>
                  <Thumb path={p.path} />
                </button>
              ))}
            </fieldset>
          )}
          {video && sound && (
            <fieldset className="stack" style={{ gap: 8 }} disabled={busy}>
              <legend>Music</legend>
              <div className="style-grid">
                <button type="button" className="style" aria-pressed={track === null} onClick={() => void pickTrack(null)}>
                  <strong>No music</strong>
                  <span className="small">Only the pictures</span>
                </button>
                {Object.entries(tracks).map(([id, t]) => (
                  <button key={id} type="button" className="style" aria-pressed={track === id} onClick={() => void pickTrack(id as TrackId)}>
                    <strong>{t.label}</strong>
                    <span className="small">{t.detail}</span>
                  </button>
                ))}
                <label className="style file-btn" data-on={track === "own" || undefined}>
                  <strong>From this computer…</strong>
                  <span className="small truncate">{music?.id === "own" ? music.name : "Choose your own song"}</span>
                  <input type="file" accept="audio/*" aria-label="Choose a song on this computer" disabled={busy} onChange={(e) => void pickMusic(e)} />
                </label>
              </div>
              <p className="small">
                {track === "own"
                  ? "Social media can mute or block songs you don’t have the rights to."
                  : "These tunes were made for TidyAI. You can use them in anything you share."}
              </p>
            </fieldset>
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
          {saved && <SavedCard key={saved.path} saved={saved} video={video} onUndone={() => setSaved({ ...saved, undone: true })} onHistory={onHistory} />}
          {kept && kept.made.length > 0 && (
            <section className="stack" style={{ gap: 8 }} aria-label="Made before">
              <span className="field-label">Made before</span>
              <ul className="made-grid">
                {kept.made.map((w) => (
                  <MadeTile key={w.path} work={w} />
                ))}
              </ul>
            </section>
          )}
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
function Preview({ scene, moving, hold, sound }: { scene: Scene | null; moving: boolean; hold: boolean; sound: AudioBuffer | null }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const time = useRef(0);
  const [playing, setPlaying] = useState(!calm());
  const [shown, setShown] = useState(0);
  // Counts how often the video started again, because the music starts again with it.
  const [lap, setLap] = useState(0);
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
      // Another screen is open, so the music has to stop as well.
      if (!canvas.current?.offsetParent) return setPlaying(false);
      const at = time.current + Math.min(0.1, (now - last) / 1000);
      if (at >= end) setLap((n) => n + 1);
      time.current = at % end;
      last = now;
      drawFrame(ctx, scene, time.current);
      setShown(time.current);
      id = requestAnimationFrame(next);
    });
    return () => cancelAnimationFrame(id);
  }, [scene, moving, playing, hold]);

  const ready = scene !== null;
  useEffect(() => {
    if (sound && ready && moving && playing && !hold) return play(sound, Math.min(time.current, total - 0.1), total);
  }, [sound, ready, moving, playing, hold, total, lap]);

  // Without frames in a hidden window, the music would run ahead.
  useEffect(() => {
    const onHide = () => document.hidden && setPlaying(false);
    document.addEventListener("visibilitychange", onHide);
    return () => document.removeEventListener("visibilitychange", onHide);
  }, []);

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
  const share = shareAction(saved.path, setError);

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

  return (
    <section className="card stack" style={{ gap: 12 }} aria-label="Saved">
      <div className="stack" style={{ gap: 4 }} role="status">
        <strong>{saved.undone ? "Undone. The file was removed." : `Saved: ${saved.path.split(/[\\/]/).pop()}`}</strong>
        {!saved.undone && <span className="small">You’ll also find it under Memories in the menu. To send it on WhatsApp, open the folder and drag the {video ? "video" : "picture"} into a chat.</span>}
      </div>
      {!saved.undone && (
        <div className="row" style={{ flexWrap: "wrap" }}>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => showFiles([saved.path]).catch((err) => setError(errorText(err)))}>
            <Icon name="folder" />
            {showLabel}
          </button>
          {share && (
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
