import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { Icon, type IconName } from "../components/Icon";
import { Thumb } from "../components/Thumb";
import { ProgressBar } from "../components/ui";
import { VideoViewer } from "../components/VideoViewer";
import { WorkProgress } from "../components/WorkProgress";
import { forgetThumbnails, useVision, type PicturePreview } from "../lib/pictures";
import { chooseFolder, countOf, errorText, formatBytes, tidy, undoProblem } from "../lib/service";
import type { AllowedFolder, RunResult } from "../lib/types";
import { length, makeCopies, makes, needsLook, videos, type Action, type Kind, type Listing, type Make, type MadeResult, type VideoFile } from "../lib/videos";
import { GetVision } from "./Images";
import { ImagesPreview } from "./ImagesPreview";

interface Finish {
  result: RunResult | null;
  /** "Saved 3 videos" */
  did: string;
  copies: boolean;
  skipped: MadeResult["skipped"];
}
type View = { kind: "browse" } | { kind: "preview"; plan: PicturePreview; copies: boolean } | ({ kind: "done" } & Finish);
type Tab = "films" | "ai" | "organize" | "edit";

interface Tool {
  title: string;
  detail: string;
  icon: IconName;
  run: { action: Action } | { make: Make };
}

const tools: Record<Tab, Tool[]> = {
  films: [
    { title: "Sort by genre", detail: "Comedy, Drama, Horror and more", icon: "grid", run: { action: { kind: "films_by_genre" } } },
    { title: "Sort by release year", detail: "One folder for each year", icon: "calendar", run: { action: { kind: "films_by_year" } } },
    { title: "Sort by decade", detail: "1990s, 2000s, 2010s", icon: "calendar", run: { action: { kind: "films_by_decade" } } },
    { title: "Sort TV shows", detail: "Show, then season", icon: "folder", run: { action: { kind: "sort_episodes" } } },
    { title: "Clean up names", detail: "“Title (2021)” and “Show S01E02”", icon: "rename", run: { action: { kind: "clean_names" } } },
  ],
  ai: [
    { title: "Rename by what they show", detail: "“VID_2041” becomes “Children playing football”", icon: "rename", run: { action: { kind: "rename_by_content", with_date: false } } },
    { title: "Rename with date and content", detail: "“2026-05-04 Children playing football”", icon: "calendar", run: { action: { kind: "rename_by_content", with_date: true } } },
    { title: "Sort by subject", detail: "People, celebrations, sports, nature and more", icon: "grid", run: { action: { kind: "by_subject" } } },
    { title: "Describe each video", detail: "Saved in one text file", icon: "file", run: { action: { kind: "describe" } } },
  ],
  organize: [
    { title: "Sort by kind", detail: "Phone clips, screen recordings, films and more", icon: "grid", run: { action: { kind: "by_kind" } } },
    { title: "Sort by month recorded", detail: "One folder for each month", icon: "calendar", run: { action: { kind: "by_month" } } },
    { title: "Rename by date recorded", detail: "“2026-05-04 10.20.30”", icon: "rename", run: { action: { kind: "rename_by_date" } } },
    { title: "Find identical copies", detail: "Moves extra copies aside to review", icon: "copy", run: { action: { kind: "copies" } } },
    { title: "Find very short videos", detail: "Often recorded by accident", icon: "clock", run: { action: { kind: "short" } } },
  ],
  edit: [
    { title: "Make smaller", detail: "720p, for WhatsApp and email", icon: "download", run: { make: "small" } },
    { title: "Make Full HD", detail: "From 4K, with good quality", icon: "desktop", run: { make: "full_hd" } },
    { title: "Convert to MP4", detail: "Plays on phones and TVs", icon: "play", run: { make: "mp4" } },
    { title: "Remove the sound", detail: "Keeps the picture", icon: "pause", run: { make: "mute" } },
    { title: "Save only the sound", detail: "As an M4A file", icon: "file", run: { make: "sound" } },
    { title: "Remove private details", detail: "Location, camera and date", icon: "shield", run: { action: { kind: "strip_details" } } },
  ],
};

const PAGE = 60;
const isMac = /Mac/i.test(navigator.userAgent);
const makesFiles = (a: Action) => a.kind === "strip_details" || a.kind === "describe";
const forFilms = (k: Kind) => k === "film" || k === "episode";

interface Props {
  folders: AllowedFolder[];
  /** The folder open on Home, to start with. */
  startFolder: string | null;
  onFoldersChanged: () => Promise<unknown>;
  onHistory: () => void;
}

/** Works out what kind of videos a folder holds, and offers what fits them. */
export function Videos({ folders, startFolder, onFoldersChanged, onHistory }: Props) {
  const [picked, setPicked] = useState<string | null>(null);
  const folder = folders.find((f) => f.path === (picked ?? startFolder))?.path ?? folders[0]?.path ?? null;
  const [view, setView] = useState<View>({ kind: "browse" });
  const [scan, setScan] = useState(0);
  const [error, setError] = useState<string | null>(null);

  async function addFolder() {
    try {
      const path = await chooseFolder();
      if (!path) return;
      await tidy.addFolder(path);
      await onFoldersChanged();
      setPicked(path);
    } catch (err) {
      setError(errorText(err));
    }
  }

  const back = () => {
    forgetThumbnails();
    setScan((n) => n + 1);
    setView({ kind: "browse" });
  };

  if (!folder) {
    return (
      <main className="main">
        <h1 className="h1">Videos</h1>
        <div className="card empty">
          <span className="tile-icon lg">
            <Icon name="play" size={24} />
          </span>
          <p className="h2">Choose a folder of videos</p>
          <p className="small">TidyAI works out what kind of videos are in it and suggests what to do. Everything happens on this computer.</p>
          <button type="button" className="btn btn-primary" onClick={() => void addFolder()}>
            Choose a folder…
          </button>
          {error && (
            <p className="error-text" role="alert">
              {error}
            </p>
          )}
        </div>
      </main>
    );
  }
  return (
    <>
      {/* Stays mounted, so the selection is still there after Cancel. */}
      <div className="stack spacer" style={{ minHeight: 0, display: view.kind === "browse" ? undefined : "none" }}>
        <Browse
          key={folder}
          folder={folder}
          folders={folders}
          scan={scan}
          addError={error}
          onFolder={setPicked}
          onAddFolder={() => void addFolder()}
          onPlan={(plan, copies) => setView({ kind: "preview", plan, copies })}
          onMade={(f) => setView({ kind: "done", ...f })}
        />
      </div>
      {view.kind === "preview" && (
        <ImagesPreview
          section="Videos"
          plan={view.plan}
          copies={view.copies}
          onCancel={() => setView({ kind: "browse" })}
          onApplied={(result) =>
            setView({
              kind: "done",
              result,
              copies: view.copies,
              did: `${result.stopped ? "Stopped. " : ""}${view.copies ? `Saved ${countOf(result.moved, "file")}` : `Changed ${countOf(result.moved, "file")}`}.`,
              skipped: [],
            })
          }
        />
      )}
      {view.kind === "done" && <Finished finish={view} folder={folder} onBack={back} onHistory={onHistory} />}
    </>
  );
}

interface BrowseProps {
  folder: string;
  folders: AllowedFolder[];
  /** Changes when files may have changed. */
  scan: number;
  addError: string | null;
  onFolder: (path: string) => void;
  onAddFolder: () => void;
  onPlan: (plan: PicturePreview, copies: boolean) => void;
  onMade: (f: Finish) => void;
}

interface Job {
  title: string;
  detail: string;
  /** Null when the total isn't known. */
  percent: number | null;
}

function Browse({ folder, folders, scan, addError, onFolder, onAddFolder, onPlan, onMade }: BrowseProps) {
  const vision = useVision();
  const ready = vision.status?.ready ?? false;
  const [subfolders, setSubfolders] = useState(true);
  const [listing, setListing] = useState<Listing | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [kind, setKind] = useState<Kind | null>(null);
  const [found, setFound] = useState<{ query: string; paths: Set<string> } | null>(null);
  const [shown, setShown] = useState(PAGE);
  const [tab, setTab] = useState<Tab | null>(null);
  const [text, setText] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [seen, setSeen] = useState(0);
  const [confirm, setConfirm] = useState<{ make: Make; list: VideoFile[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [job, setJob] = useState<Job | null>(null);
  const [error, setError] = useState<string | null>(null);
  const stop = useRef<AbortController | null>(null);

  const load = useCallback(async () => {
    const list = await videos.list(folder, subfolders, ready);
    const here = new Set(list.videos.map((v) => v.path));
    setListing(list);
    setSelected((s) => new Set([...s].filter((p) => here.has(p))));
    setFound((f) => {
      const paths = new Set([...(f?.paths ?? [])].filter((p) => here.has(p)));
      return f && paths.size > 0 ? { ...f, paths } : null;
    });
    setKind((k) => (list.groups.some((g) => g.kind === k) ? k : null));
    setSeen(await videos.seen());
  }, [folder, subfolders, ready]);

  useEffect(() => {
    load().catch((err) => setError(errorText(err)));
  }, [load, scan]);

  // Leaving the folder or the app stops what is running.
  useEffect(() => () => stop.current?.abort(), []);

  const all = useMemo(() => listing?.videos ?? [], [listing]);
  const visible = useMemo(() => all.filter((v) => (!kind || v.kind === kind) && (!found || found.paths.has(v.path))), [all, kind, found]);
  // The selection wins, then what is on screen.
  const target = selected.size > 0 ? all.filter((v) => selected.has(v.path)) : visible;
  const filtered = selected.size > 0 || kind !== null || found !== null;
  const films = all.filter((v) => v.kind === "film");
  const hasFilms = all.some((v) => forFilms(v.kind));
  const main = listing?.groups[0]?.kind;
  // A folder of films opens in film mode.
  const now: Tab = tab === "films" && !hasFilms ? "organize" : (tab ?? (main && forFilms(main) ? "films" : ready ? "ai" : "organize"));

  async function run(work: (stop: AbortSignal) => Promise<void>) {
    const control = new AbortController();
    stop.current = control;
    setBusy(true);
    setError(null);
    setConfirm(null);
    try {
      await work(control.signal);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
      setJob(null);
      stop.current = null;
    }
  }

  /** Shows videos to the AI model, except those it has seen. False if stopped. */
  async function look(list: VideoFile[], signal: AbortSignal): Promise<{ failed: number; why: string | null; stopped: boolean }> {
    const todo = list.filter((v) => !v.look);
    let [failed, why, started]: [number, string | null, number] = [0, null, 0];
    for (const [i, v] of todo.entries()) {
      if (signal.aborted) break;
      const left = i > 1 ? ((Date.now() - started) / (i - 1)) * (todo.length - i) : null;
      const time = left === null ? "The first one takes longer, because the AI model has to start" : left < 60_000 ? "Less than a minute left" : `About ${countOf(Math.round(left / 60_000), "minute")} left`;
      setJob({ title: `Watching video ${i + 1} of ${todo.length}`, detail: `${time} · ${v.name}`, percent: Math.round((i / todo.length) * 100) });
      try {
        if (!(await videos.look(v))) failed++;
      } catch (err) {
        failed++;
        why ??= errorText(err);
      }
      if (i === 0) started = Date.now();
    }
    setJob(null);
    if (todo.length > 0) await load();
    if (todo.length > 0 && failed === todo.length && todo.length === list.length) throw why ?? "The AI model couldn’t describe these videos.";
    return { failed, why, stopped: signal.aborted };
  }

  /** `only` is empty for everything here. */
  const plan = (action: Action, list: VideoFile[], everything: boolean) =>
    run(async (signal) => {
      if (needsLook(action)) await look(list, signal);
      const only = everything ? [] : list.map((v) => v.path);
      onPlan(await videos.preview({ folder, subfolders, only, picked: selected.size > 0 }, action), makesFiles(action));
    });

  const make = (what: Make, list: VideoFile[]) =>
    run(async (signal) => {
      const r = await makeCopies(list, folder, what, signal, (p) =>
        setJob({ title: `${makes[what].title}: video ${p.index + 1} of ${list.length}`, detail: p.name, percent: Math.round(p.done * 100) }),
      );
      if (!r.saved) {
        throw r.stopped ? "Stopped. Nothing was saved." : list.length === 1 ? `${r.skipped[0].name}: ${r.skipped[0].why}` : `Nothing was saved. ${r.skipped[0].why}`;
      }
      onMade({ result: r.saved, copies: true, did: `${r.stopped ? "Stopped. " : ""}Saved ${countOf(r.saved.moved, "file")}.`, skipped: r.skipped });
    });

  function submit(e: FormEvent) {
    e.preventDefault();
    const query = text.trim();
    if (!query || busy || !ready) return;
    void run(async (signal) => {
      const { stopped } = await look(all, signal);
      const paths = await videos.find({ folder, subfolders, only: [], picked: false }, query);
      if (paths.length === 0) throw `No videos of “${query}” found${stopped ? " so far. You stopped it early, so it didn’t check every video." : "."}`;
      setSelected(new Set());
      setKind(null);
      setShown(PAGE);
      setFound({ query, paths: new Set(paths) });
    });
  }

  function toggle(path: string) {
    setSelected((s) => {
      const next = new Set(s);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  }

  const at = visible.findIndex((v) => v.path === open);
  const empty = listing !== null && all.length === 0;
  return (
    <main className="main">
      <header className="row" style={{ flexWrap: "wrap" }}>
        <div className="spacer">
          <h1 className="h1">Videos</h1>
          <p className="muted">Sort, name, find and shrink videos. They never leave this computer.</p>
        </div>
        <select className="select" aria-label="Folder" value={folder} disabled={busy} onChange={(e) => onFolder(e.currentTarget.value)}>
          {folders.map((f) => (
            <option key={f.path} value={f.path}>
              {f.name}
            </option>
          ))}
        </select>
        <button type="button" className="btn btn-sm" disabled={busy} onClick={onAddFolder}>
          <Icon name="plus" size={16} />
          Add folder
        </button>
      </header>

      {(error ?? addError) && (
        <p className="error-text" role="alert">
          {error ?? addError}
        </p>
      )}
      {busy && <Working job={job} onStop={() => stop.current?.abort()} />}
      {!listing && !error && (
        <p className="small" role="status">
          Looking for videos…
        </p>
      )}

      {listing && !empty && (
        <section className="stack" style={{ gap: 10 }} aria-labelledby="video-kinds">
          <h2 id="video-kinds" className="h2">
            What is in here
          </h2>
          <div className="row" style={{ flexWrap: "wrap", gap: 8 }}>
            {listing.groups.map((g) => (
              <button
                key={g.kind}
                type="button"
                className="chip"
                aria-pressed={kind === g.kind}
                onClick={() => {
                  setFound(null);
                  setSelected(new Set());
                  setShown(PAGE);
                  setKind(kind === g.kind ? null : g.kind);
                }}
              >
                <strong>{g.label}</strong> {g.count.toLocaleString()} · {formatBytes(g.bytes)}
              </button>
            ))}
          </div>
          {hasFilms && <FilmFacts films={films} />}
        </section>
      )}

      {listing && listing.suggestions.length > 0 && !filtered && (
        <section className="stack" style={{ gap: 10 }} aria-labelledby="video-suggestions">
          <h2 id="video-suggestions" className="h2">
            Suggested for this folder
          </h2>
          {listing.suggestions.map((s) => (
            <button
              key={s.title}
              type="button"
              className="suggestion"
              disabled={busy}
              onClick={() => {
                const only = new Set(s.only);
                void plan(s.action, all.filter((v) => only.has(v.path)), false);
              }}
            >
              <Icon name="sparkle" />
              <span className="stack spacer">
                <span className="title">{s.title}</span>
                <span className="reason muted">{s.reason}.</span>
              </span>
            </button>
          ))}
        </section>
      )}

      {vision.status && !ready && !empty && <GetVision vision={vision} what="videos" />}

      {ready && !empty && (
        <form className="request-box" onSubmit={submit}>
          <Icon name="search" />
          <input
            value={text}
            onChange={(e) => setText(e.currentTarget.value)}
            aria-label="Find videos by what they show"
            placeholder="Find videos by what they show, such as: birthday cake"
            disabled={busy}
            maxLength={300}
            autoComplete="off"
          />
          <button type="submit" className="send-btn" aria-label="Find" disabled={busy || !text.trim()}>
            <Icon name="send" />
          </button>
        </form>
      )}

      {listing && !empty && (
        <section className="stack" style={{ gap: 12 }} aria-label="What to do">
          <div className="row" style={{ flexWrap: "wrap" }}>
            <div className="tabs" role="group" aria-label="Kind of task">
              {(
                [
                  ["films", "Films and shows"],
                  ["ai", "With AI"],
                  ["organize", "Organize"],
                  ["edit", "Edit copies"],
                ] as const
              )
                .filter(([id]) => id !== "films" || hasFilms)
                .map(([id, label]) => (
                  <button key={id} type="button" aria-pressed={now === id} onClick={() => setTab(id)}>
                    {label}
                  </button>
                ))}
            </div>
            <span className="small spacer">
              {selected.size > 0 ? `For the ${countOf(selected.size, "video")} you selected` : filtered ? `For the ${countOf(target.length, "video")} shown` : `For all ${countOf(target.length, "video")}`}
              {now === "edit" && ". Originals stay as they are."}
              {now === "ai" && !ready && vision.status && ". Needs the AI model above."}
            </span>
          </div>
          <div className="tool-grid">
            {tools[now].map((t) => (
              <button
                key={t.title}
                type="button"
                className="tool"
                disabled={busy || target.length === 0 || (now === "ai" && !ready)}
                onClick={() => ("make" in t.run ? setConfirm({ make: t.run.make, list: target }) : void plan(t.run.action, target, !filtered))}
              >
                <Icon name={t.icon} />
                <span className="stack" style={{ minWidth: 0 }}>
                  <span className="tool-title">{t.title}</span>
                  <span className="small">{t.detail}</span>
                </span>
              </button>
            ))}
          </div>
          {confirm && (
            <div className="card row" style={{ gap: 16, flexWrap: "wrap" }} role="group" aria-label={makes[confirm.make].title}>
              <div className="stack spacer" style={{ gap: 4, minWidth: 260 }}>
                <strong>
                  {makes[confirm.make].title}: {countOf(confirm.list.length, "video")}, {formatBytes(confirm.list.reduce((n, v) => n + v.sizeBytes, 0))}
                </strong>
                <p className="small">
                  The new files go to “TidyAI copies / {makes[confirm.make].group}”, and your originals stay as they are. Long videos can take as long as they play. You can stop at any time and undo it later.
                </p>
              </div>
              <button type="button" className="btn btn-sm" onClick={() => setConfirm(null)}>
                Cancel
              </button>
              <button type="button" className="btn btn-sm btn-primary" onClick={() => void make(confirm.make, confirm.list)}>
                Start
              </button>
            </div>
          )}
        </section>
      )}

      {listing && (
        <section className="stack" style={{ gap: 12 }} aria-label="Videos">
          <div className="row" style={{ flexWrap: "wrap", gap: 16 }}>
            <strong className="spacer">{found ? `${countOf(visible.length, "video")} of “${found.query}”` : countOf(visible.length, "video")}</strong>
            {(found || kind) && (
              <button
                type="button"
                className="link-btn"
                onClick={() => {
                  setFound(null);
                  setKind(null);
                }}
              >
                Show all videos
              </button>
            )}
            {visible.length > 0 && (
              <button type="button" className="link-btn" onClick={() => setSelected(selected.size > 0 ? new Set() : new Set(visible.map((v) => v.path)))}>
                {selected.size > 0 ? "Clear selection" : "Select all"}
              </button>
            )}
            <label className="choice small">
              <input
                type="checkbox"
                checked={subfolders}
                disabled={busy}
                onChange={(e) => {
                  setFound(null);
                  setSubfolders(e.currentTarget.checked);
                }}
              />
              Include subfolders
            </label>
          </div>
          {found && <p className="small">The AI model picked these from a few moments of each video, so it can miss some or be wrong.</p>}
          {listing.onlineOnly > 0 && <p className="small">{countOf(listing.onlineOnly, "video")} left out because they are only in the cloud.</p>}
          {listing.cutOff && <p className="small">This folder has more videos than TidyAI lists at once. Choose a subfolder to see the others.</p>}
          {empty && <p className="small">There are no videos in this folder.</p>}
          <ul className="picture-grid videos">
            {visible.slice(0, shown).map((v) => (
              <Tile key={v.path} video={v} selected={selected.has(v.path)} onToggle={toggle} onOpen={setOpen} />
            ))}
          </ul>
          {visible.length > shown && (
            <button type="button" className="btn" style={{ alignSelf: "center" }} onClick={() => setShown(shown + PAGE * 2)}>
              Show more ({(visible.length - shown).toLocaleString()} left)
            </button>
          )}
        </section>
      )}

      {seen > 0 && (
        <footer className="row small" style={{ flexWrap: "wrap", gap: 16 }}>
          <span>TidyAI remembers descriptions of {countOf(seen, "video")}, so it doesn’t have to watch again.</span>
          <button
            type="button"
            className="link-btn"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await videos.forget();
                await load();
              })
            }
          >
            Forget them
          </button>
        </footer>
      )}

      {at >= 0 && (
        <VideoViewer
          key={visible[at].path}
          video={visible[at]}
          onClose={() => setOpen(null)}
          onPrevious={at > 0 ? () => setOpen(visible[at - 1].path) : undefined}
          onNext={at < visible.length - 1 ? () => setOpen(visible[at + 1].path) : undefined}
        />
      )}
    </main>
  );
}

/** What TidyAI's list of films says about the films here. */
function FilmFacts({ films }: { films: VideoFile[] }) {
  if (films.length === 0) return null;
  const known = films.filter((v) => v.film && v.film.genres.length > 0);
  const counts = new Map<string, number>();
  for (const v of known) for (const g of v.film!.genres) counts.set(g, (counts.get(g) ?? 0) + 1);
  const top = [...counts].sort((a, b) => b[1] - a[1]).slice(0, 6);
  const years = films.flatMap((v) => v.film?.year ?? []);
  const [from, to] = [Math.min(...years), Math.max(...years)];
  return (
    <p className="small">
      {top.length > 0 && <>Genres: {top.map(([g, n]) => `${g} (${n})`).join(", ")}. </>}
      {years.length > 0 && (from === to ? `Released in ${from}. ` : `Released from ${from} to ${to}. `)}
      {known.length < films.length && `${countOf(films.length - known.length, "film")} not in TidyAI’s own list of films. `}
      Film names are looked up on this computer, not online.
    </p>
  );
}

/** Progress of work in the window, or else of work in Rust. */
function Working({ job, onStop }: { job: Job | null; onStop: () => void }) {
  const [stopping, setStopping] = useState(false);
  if (!job) {
    return (
      <div className="working">
        <WorkProgress />
        <p className="small working-first" role="status">
          Working on it…
        </p>
      </div>
    );
  }
  return (
    <div className="card stack" style={{ gap: 10 }} role="status">
      <div className="row" style={{ gap: 12 }}>
        <div className="spacer" style={{ minWidth: 0 }}>
          <strong>{job.title}</strong>
          <div className="small truncate">{job.detail}</div>
        </div>
        <button
          type="button"
          className="btn btn-sm"
          disabled={stopping}
          onClick={() => {
            setStopping(true);
            onStop();
          }}
        >
          {stopping ? "Stopping…" : "Stop here"}
        </button>
      </div>
      <div className="row">
        <ProgressBar value={job.percent} label={job.title} />
      </div>
      <span className="small">This happens on this computer, and your originals stay as they are.</span>
    </div>
  );
}

function Tile({ video: v, selected, onToggle, onOpen }: { video: VideoFile; selected: boolean; onToggle: (path: string) => void; onOpen: (path: string) => void }) {
  const film = v.film && [v.film.year, ...v.film.genres.slice(0, 2)].filter(Boolean).join(" · ");
  return (
    <li className="picture" data-selected={selected || undefined}>
      <button type="button" className="picture-open" aria-label={`Open ${v.name}`} onClick={() => onOpen(v.path)}>
        <Thumb path={v.path} />
        {v.seconds !== null && <span className="video-length">{length(v.seconds)}</span>}
      </button>
      <label className="picture-name" title={v.folder ? `${v.folder} / ${v.name}` : v.name}>
        <input type="checkbox" checked={selected} onChange={() => onToggle(v.path)} />
        <span className="stack" style={{ minWidth: 0 }}>
          <span className="truncate">{v.film?.title ?? v.name}</span>
          {film && <span className="small truncate">{film}</span>}
        </span>
      </label>
    </li>
  );
}

function Finished({ finish, folder, onBack, onHistory }: { finish: Finish; folder: string; onBack: () => void; onHistory: () => void }) {
  const { result, did, copies, skipped } = finish;
  const [undone, setUndone] = useState(false);
  const [undoing, setUndoing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function undo() {
    setUndoing(true);
    setError(null);
    try {
      const problem = undoProblem(await tidy.undoRun(result!.runId));
      if (problem) setError(problem);
      else setUndone(true);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setUndoing(false);
    }
  }

  const inUse = result?.skippedInUse ?? 0;
  return (
    <main className="main">
      <section className="card done-card">
        <span className={`done-check${undone ? " undone" : ""}`}>
          <Icon name={undone ? "undo" : "check"} size={34} />
        </span>
        <h1 className="h1" style={{ fontSize: 28 }} role="status">
          {undone ? (copies ? `Undone. The new files are in the ${isMac ? "Trash" : "Recycle Bin"}.` : "Undone. Videos are back where they were.") : did}
        </h1>
        {!undone && copies && <p className="muted">They are in “TidyAI copies” inside {result?.folderName}. Your originals didn’t change.</p>}
        {!undone && inUse > 0 && (
          <p className="muted">
            {countOf(inUse, "file")} {inUse === 1 ? "was" : "were"} skipped. History shows why.
          </p>
        )}
        {!undone && skipped.length > 0 && (
          <ul className="small" style={{ textAlign: "left", margin: 0 }}>
            {skipped.slice(0, 8).map((s) => (
              <li key={s.name}>
                {s.name}: {s.why}
              </li>
            ))}
            {skipped.length > 8 && <li>and {countOf(skipped.length - 8, "other video")}</li>}
          </ul>
        )}
        {error && (
          <p className="error-text" role="alert">
            {error}
          </p>
        )}
        <div className="row" style={{ flexWrap: "wrap", justifyContent: "center" }}>
          {!undone && result && result.moved > 0 && (
            <button type="button" className="btn btn-lg btn-undo" onClick={undo} disabled={undoing}>
              <Icon name="undo" />
              {undoing ? "Undoing…" : "Undo all changes"}
            </button>
          )}
          <button type="button" className="btn btn-lg btn-primary" onClick={onBack} disabled={undoing}>
            Back to videos
          </button>
        </div>
        <div className="row" style={{ gap: 24 }}>
          <button
            type="button"
            className="link-btn"
            onClick={() => {
              const sep = folder.includes("\\") ? "\\" : "/";
              revealItemInDir(copies && !undone ? `${folder.replace(/[\\/]$/, "")}${sep}TidyAI copies` : folder).catch(() => {});
            }}
          >
            Open folder
          </button>
          <button type="button" className="link-btn" onClick={onHistory}>
            View in History
          </button>
        </div>
      </section>
    </main>
  );
}
