import { useCallback, useEffect, useMemo, useState, type FormEvent } from "react";
import { ChangesCard, ShowFiles, useRun } from "../components/Changes";
import { Icon, type IconName } from "../components/Icon";
import { PictureViewer } from "../components/PictureViewer";
import { Thumb } from "../components/Thumb";
import { ProgressBar } from "../components/ui";
import { WorkProgress } from "../components/WorkProgress";
import { album, type Kept } from "../lib/album";
import { pictures, useVision, type Action, type Listing, type Moment, type PictureFile, type PicturePreview, type Remembered } from "../lib/pictures";
import { chooseFolder, countOf, describeDownload, describeScan, errorText, formatBytes, percentOf, tidy, useRefresh, type Refresh } from "../lib/service";
import type { AllowedFolder, RunResult } from "../lib/types";
import { ImagesPreview } from "./ImagesPreview";
import { Moments } from "./Moments";

type View = { kind: "browse" } | { kind: "preview"; plan: PicturePreview; action: Action } | { kind: "done"; result: RunResult; action: Action } | ({ kind: "memories" } & Remember);
type Tab = "ai" | "organize" | "edit" | "memories";

/** Moments to choose from, or one from photos the user selected. */
interface Remember {
  moments: Moment[];
  /** The same moments in the Memories screen, if they were kept. */
  kept: Kept[];
  chosen: boolean;
  note: string;
}

interface Tool {
  title: string;
  detail: string;
  icon: IconName;
  action: Action;
}

const edit = (e: Extract<Action, { kind: "edit" }>["edit"]): Action => ({ kind: "edit", edit: e });

const tools: Record<Exclude<Tab, "memories">, Tool[]> = {
  ai: [
    { title: "Rename by what they show", detail: "“IMG_2041” becomes “Two dogs on a beach”", icon: "rename", action: { kind: "rename_by_content", with_date: false } },
    { title: "Rename with date and content", detail: "“2026-05-04 Two dogs on a beach”", icon: "calendar", action: { kind: "rename_by_content", with_date: true } },
    { title: "Sort by subject", detail: "Folders for people, animals, food and more", icon: "grid", action: { kind: "sort_by_subject" } },
    { title: "Describe each picture", detail: "Saved in one text file", icon: "file", action: { kind: "describe" } },
    { title: "Copy the text in pictures", detail: "From signs, notes, receipts and slides", icon: "eye", action: { kind: "read_text" } },
  ],
  organize: [
    { title: "Sort by month taken", detail: "One folder for each month", icon: "calendar", action: { kind: "group_by_month" } },
    { title: "Rename by date taken", detail: "“2026-05-04 10.20.30”", icon: "rename", action: { kind: "rename_by_date" } },
    { title: "Find pictures that look alike", detail: "Moves extra shots aside to review", icon: "copy", action: { kind: "similar" } },
    { title: "Find blurry pictures", detail: "Moves them aside to review", icon: "search", action: { kind: "blurry" } },
  ],
  edit: [
    { title: "Make files smaller", detail: "For email and the web", icon: "download", action: edit({ kind: "compress" }) },
    { title: "Convert to JPG", detail: "Also from iPhone HEIC photos", icon: "image", action: edit({ kind: "convert", format: "jpg" }) },
    { title: "Convert to PNG", detail: "No quality loss", icon: "image", action: edit({ kind: "convert", format: "png" }) },
    { title: "Remove private details", detail: "Location, camera and date", icon: "shield", action: edit({ kind: "strip_details" }) },
    { title: "Improve light and contrast", detail: "For dark or flat photos", icon: "sparkle", action: edit({ kind: "enhance" }) },
    { title: "Black and white", detail: "Removes the color", icon: "image", action: edit({ kind: "gray" }) },
    { title: "Turn right", detail: "90 degrees", icon: "undo", action: edit({ kind: "rotate", turn: "right" }) },
    { title: "Turn left", detail: "90 degrees", icon: "undo", action: edit({ kind: "rotate", turn: "left" }) },
    { title: "Mirror", detail: "Swaps left and right", icon: "copy", action: edit({ kind: "mirror" }) },
    { title: "Crop to square", detail: "Keeps the middle", icon: "grid", action: edit({ kind: "square" }) },
    { title: "Put in one PDF", detail: "One page for each picture", icon: "file", action: { kind: "pdf" } },
  ],
};

const sizes = [
  { max: 1080, label: "1080 pixels, social media" },
  { max: 1920, label: "1920 pixels, full screen" },
  { max: 2560, label: "2560 pixels, large" },
  { max: 3840, label: "3840 pixels, 4K" },
];

/** Photos in a memory that the user puts together. The Rust core has the same limit. */
const MOST_CHOSEN = 20;

/** How many pictures show at first, and with each "Show more". */
const PAGE = 120;

const isMac = /Mac/i.test(navigator.userAgent);
const makesCopies = (a: Action) => ["edit", "pdf", "describe", "read_text"].includes(a.kind);

/** Works on folders of pictures: with the AI model, by date, or as edited copies. */
export function Images({ folders, startFolder, onFoldersChanged, onHistory }: Props) {
  const [picked, setPicked] = useState<string | null>(null);
  const folder = folders.find((f) => f.path === (picked ?? startFolder))?.path ?? folders[0]?.path ?? null;
  const [view, setView] = useState<View>({ kind: "browse" });
  const refresh = useRefresh();

  async function addFolder() {
    const path = await chooseFolder();
    if (!path) return;
    await tidy.addFolder(path);
    await onFoldersChanged();
    setPicked(path);
  }

  if (!folder) return <NoFolder onAdd={addFolder} />;
  return (
    <>
      {/* Stays mounted, so the selection is still there after Cancel. */}
      <div className="stack spacer" style={{ minHeight: 0, display: view.kind === "browse" ? undefined : "none" }}>
        <Browse
          key={folder}
          folder={folder}
          folders={folders}
          refresh={refresh}
          onFolder={setPicked}
          onAddFolder={addFolder}
          onPlan={(plan, action) => setView({ kind: "preview", plan, action })}
          onMemories={(m) => setView({ kind: "memories", ...m })}
        />
      </div>
      {view.kind === "memories" && (
        <Moments folder={folder} moments={view.moments} kept={view.kept} chosen={view.chosen} note={view.note} onBack={() => setView({ kind: "browse" })} onHistory={onHistory} />
      )}
      {view.kind === "preview" && (
        <ImagesPreview
          plan={view.plan}
          copies={makesCopies(view.action)}
          onCancel={() => setView({ kind: "browse" })}
          onApplied={(result) => setView({ kind: "done", result, action: view.action })}
        />
      )}
      {view.kind === "done" && <Finished result={view.result} action={view.action} folder={folder} onBack={() => setView({ kind: "browse" })} onHistory={onHistory} />}
    </>
  );
}

interface Props {
  folders: AllowedFolder[];
  /** The folder open on Home, to start with. */
  startFolder: string | null;
  onFoldersChanged: () => Promise<unknown>;
  onHistory: () => void;
}

function NoFolder({ onAdd }: { onAdd: () => Promise<void> }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <main className="main">
      <h1 className="h1">Images</h1>
      <div className="card empty">
        <span className="tile-icon lg">
          <Icon name="image" size={24} />
        </span>
        <p className="h2">Choose a folder of pictures</p>
        <p className="small">TidyAI can find, sort, rename and edit them. Everything happens on this computer.</p>
        <button type="button" className="btn btn-primary" onClick={() => onAdd().catch((err) => setError(errorText(err)))}>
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

interface BrowseProps {
  folder: string;
  folders: AllowedFolder[];
  /** Changes when files did. */
  refresh: Refresh;
  onFolder: (path: string) => void;
  onAddFolder: () => Promise<void>;
  onPlan: (plan: PicturePreview, action: Action) => void;
  onMemories: (memories: Remember) => void;
}

function Browse({ folder, folders, refresh, onFolder, onAddFolder, onPlan, onMemories }: BrowseProps) {
  const vision = useVision();
  const [subfolders, setSubfolders] = useState(true);
  const [listing, setListing] = useState<Listing | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [found, setFound] = useState<{ query: string; paths: Set<string>; note: string } | null>(null);
  const [shown, setShown] = useState(PAGE);
  const [chosenTab, setTab] = useState<Tab>("ai");
  const [size, setSize] = useState(1920);
  const [text, setText] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [seen, setSeen] = useState<Remembered>({ described: 0, checkedForFaces: 0 });
  const [people, setPeople] = useState(false);
  const [offered, setOffered] = useState(true);
  const [rescans, setRescans] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    const list = await pictures.list(folder, subfolders);
    const here = new Set(list.pictures.map((p) => p.path));
    const still = (paths: Set<string>) => new Set([...paths].map((p) => refresh.moved.get(p) ?? p).filter((p) => here.has(p)));
    setListing(list);
    setSelected((s) => still(s));
    setFound((f) => {
      const paths = f && still(f.paths);
      return f && paths && paths.size > 0 ? { ...f, paths } : null;
    });
    setSeen(await pictures.seen());
  }, [folder, subfolders, refresh]);

  useEffect(() => {
    load().catch((err) => setError(errorText(err)));
  }, [load]);

  // A quick check on this computer. Without photos of people there is nothing to offer.
  useEffect(() => {
    let live = true;
    setPeople(false);
    pictures
      .momentsOffered()
      .then(async (on) => {
        if (!live) return;
        setOffered(on);
        const has = on && (await pictures.hasPeople(folder, subfolders));
        if (!live) return;
        setPeople(has);
        setSeen(await pictures.seen());
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [folder, subfolders, refresh, offered, rescans]);

  const visible = useMemo(() => (listing?.pictures ?? []).filter((p) => !found || found.paths.has(p.path)), [listing, found]);
  // The selection wins, then the search result, then everything.
  const only = selected.size > 0 ? [...selected] : found ? [...found.paths] : [];
  const scope = { folder, subfolders, only };
  const count = only.length || (listing?.pictures.length ?? 0);
  const ready = vision.status?.ready ?? false;
  const tab = chosenTab === "memories" && !people ? "ai" : chosenTab;

  async function run(work: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
      pictures.seen().then(setSeen, () => {});
    }
  }

  async function rescan() {
    setListing(null);
    await tidy.rescanFolder(folder);
    await load();
    setRescans((n) => n + 1);
  }

  const plan = async (action: Action, request: string | null = null) => onPlan(await pictures.preview(scope, action, request), action);

  async function find(query: string) {
    const result = await pictures.find(scope, query);
    if (result.paths.length === 0) {
      setError(
        result.stopped
          ? `No pictures of “${query}” found so far. You stopped it early, so it didn’t check every picture.`
          : `No pictures of “${query}” found among the ${result.looked.toLocaleString()} TidyAI looked at.`,
      );
      return;
    }
    const notes = [];
    if (result.stopped) notes.push("You stopped it early, so it didn’t check every picture.");
    if (result.failed > 0) notes.push(`${countOf(result.failed, "picture")} couldn’t be read.`);
    setSelected(new Set());
    setShown(PAGE);
    setFound({ query, paths: new Set(result.paths), note: notes.join(" ") });
  }

  async function findMoments() {
    const found = await pictures.moments(scope);
    if (found.moments.length === 0) {
      setError(
        found.stopped
          ? "No moments found so far. You stopped it early, so it didn’t check every photo."
          : `No moments found among ${countOf(found.looked, "photo")}. TidyAI looks for a few sharp photos with people from the same days or years. You can also select photos yourself.`,
      );
      return;
    }
    const notes = [`From ${countOf(found.looked, "photo")}.`];
    if (found.stopped) notes.push("You stopped it early, so it didn’t check every photo.");
    if (found.failed > 0) notes.push(`${countOf(found.failed, "photo")} couldn’t be read.`);
    // Without a place to keep them they can still be used now.
    const kept = await album.keep(folder, found.moments, false).catch(() => []);
    onMemories({ moments: found.moments, kept, chosen: false, note: notes.join(" ") });
  }

  async function useSelected() {
    const photos = await pictures.momentPhotos(scope);
    onMemories({ moments: [{ kind: "people", title: "", subtitle: "", photos }], kept: [], chosen: true, note: "" });
  }

  function submit(e: FormEvent) {
    e.preventDefault();
    const request = text.trim();
    if (!request || busy || !ready) return;
    void run(async () => {
      const u = await pictures.understand(request);
      if (u.kind === "nothing") setError("TidyAI can’t do that with pictures yet. Try the buttons below, or say what to look for.");
      else if (u.kind === "find") await find(u.query);
      else await plan(u.action, request);
    });
  }

  function toggle(path: string) {
    setSelected((s) => {
      const next = new Set(s);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  }

  const at = visible.findIndex((p) => p.path === open);
  const empty = listing?.pictures.length === 0;
  return (
    <main className="main">
      <header className="row" style={{ flexWrap: "wrap" }}>
        <div className="spacer">
          <h1 className="h1">Images</h1>
          <p className="muted">Find, sort, rename and edit pictures. They never leave this computer.</p>
        </div>
        <select className="select" aria-label="Folder" value={folder} disabled={busy} onChange={(e) => onFolder(e.currentTarget.value)}>
          {folders.map((f) => (
            <option key={f.path} value={f.path}>
              {f.name}
            </option>
          ))}
        </select>
        <button type="button" className="btn btn-sm" disabled={busy || (!listing && !error)} title="Look through the folder again" onClick={() => void run(rescan)}>
          <Icon name="rescan" size={16} />
          Rescan
        </button>
        <button type="button" className="btn btn-sm" disabled={busy} onClick={() => onAddFolder().catch((err) => setError(errorText(err)))}>
          <Icon name="plus" size={16} />
          Add folder
        </button>
      </header>

      {vision.status && !ready && <GetVision vision={vision} />}

      {ready && !empty && (
        <form className="stack" style={{ gap: 6 }} onSubmit={submit}>
          <div className="request-box">
            <Icon name="sparkle" />
            <input
              value={text}
              onChange={(e) => setText(e.currentTarget.value)}
              aria-label="Say what to find or do"
              placeholder="Try: photos with a dog, or: make these black and white"
              disabled={busy}
              maxLength={300}
              autoComplete="off"
            />
            <button type="submit" className="send-btn" aria-label="Send" disabled={busy || !text.trim()}>
              <Icon name="send" />
            </button>
          </div>
        </form>
      )}

      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      {busy && <Working />}

      {!empty && listing && (
        <section className="stack" style={{ gap: 12 }} aria-label="What to do">
          <div className="row" style={{ flexWrap: "wrap" }}>
            <div className="tabs" role="group" aria-label="Kind of task">
              {(
                [
                  ["ai", "With AI"],
                  ["organize", "Organize"],
                  ["edit", "Edit copies"],
                  ...(people ? ([["memories", "Memories"]] as const) : []),
                ] as const
              ).map(([id, label]) => (
                <button key={id} type="button" aria-pressed={tab === id} onClick={() => setTab(id)}>
                  {label}
                </button>
              ))}
            </div>
            <span className="small spacer">
              {selected.size > 0
                ? `For the ${countOf(selected.size, "picture")} you selected`
                : found
                  ? `For the ${countOf(found.paths.size, "picture")} found`
                  : `For all ${countOf(count, "picture")}`}
              {tab === "edit" && ". Originals stay as they are."}
              {tab === "ai" && !ready && vision.status && ". Needs the AI model above."}
            </span>
          </div>
          <div className="tool-grid">
            {tab === "edit" && (
              <div className="tool">
                <Icon name="grid" />
                <span className="stack" style={{ minWidth: 0 }}>
                  <button type="button" className="tool-title" disabled={busy} onClick={() => run(() => plan(edit({ kind: "resize", max: size })))}>
                    Resize
                  </button>
                  <select className="tool-select" aria-label="Longest side" value={size} onChange={(e) => setSize(Number(e.currentTarget.value))}>
                    {sizes.map((s) => (
                      <option key={s.max} value={s.max}>
                        {s.label}
                      </option>
                    ))}
                  </select>
                </span>
              </div>
            )}
            {tab === "memories" && (
              <>
                <button type="button" className="tool" disabled={busy} onClick={() => run(findMoments)}>
                  <Icon name="sparkle" />
                  <span className="stack" style={{ minWidth: 0 }}>
                    <span className="tool-title">Find moments</span>
                    <span className="small">Trips, special days and this week in past years</span>
                  </span>
                </button>
                <button type="button" className="tool" disabled={busy || selected.size === 0 || selected.size > MOST_CHOSEN} onClick={() => run(useSelected)}>
                  <Icon name="play" />
                  <span className="stack" style={{ minWidth: 0 }}>
                    <span className="tool-title">Use the photos I selected</span>
                    <span className="small">For a collage, a framed photo or a video. Select 1 to {MOST_CHOSEN} below.</span>
                  </span>
                </button>
              </>
            )}
            {tab !== "memories" && tools[tab].map((t) => (
              <button key={t.title} type="button" className="tool" disabled={busy || (tab === "ai" && !ready)} onClick={() => run(() => plan(t.action))}>
                <Icon name={t.icon} />
                <span className="stack" style={{ minWidth: 0 }}>
                  <span className="tool-title">{t.title}</span>
                  <span className="small">{t.detail}</span>
                </span>
              </button>
            ))}
          </div>
        </section>
      )}

      <section className="stack" style={{ gap: 12 }} aria-label="Pictures">
        <div className="row" style={{ flexWrap: "wrap", gap: 16 }}>
          <strong className="spacer">
            {!listing ? "Looking for pictures…" : found ? `${countOf(found.paths.size, "picture")} of “${found.query}”` : countOf(listing.pictures.length, "picture")}
            {listing && <span className="small" style={{ fontWeight: 400 }}> · {describeScan(listing)}</span>}
          </strong>
          {found && (
            <button type="button" className="link-btn" onClick={() => setFound(null)}>
              Show all pictures
            </button>
          )}
          {visible.length > 0 &&
            (selected.size > 0 ? (
              <button type="button" className="link-btn" onClick={() => setSelected(new Set())}>
                Clear selection
              </button>
            ) : (
              <button type="button" className="link-btn" onClick={() => setSelected(new Set(visible.map((p) => p.path)))}>
                Select all
              </button>
            ))}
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
        {found && <p className="small">{found.note} The AI model picked these, and it can miss some or be wrong.</p>}
        {listing && listing.onlineOnly > 0 && <p className="small">{countOf(listing.onlineOnly, "picture")} left out because they are only in the cloud.</p>}
        {listing?.cutOff && <p className="small">This folder has more pictures than TidyAI lists at once. Choose a subfolder to see the others.</p>}
        {empty && <p className="small">There are no pictures in this folder. TidyAI opens JPG, PNG, HEIC, WebP, GIF, BMP and TIFF.</p>}
        <ul className="picture-grid">
          {visible.slice(0, shown).map((p) => (
            <Tile key={p.path} picture={p} selected={selected.has(p.path)} onToggle={toggle} onOpen={setOpen} />
          ))}
        </ul>
        {visible.length > shown && (
          <button type="button" className="btn" style={{ alignSelf: "center" }} onClick={() => setShown(shown + PAGE * 2)}>
            Show more ({(visible.length - shown).toLocaleString()} left)
          </button>
        )}
      </section>

      {!empty && (
        <footer className="row small" style={{ flexWrap: "wrap", gap: 16 }}>
          <label className="choice">
            <input
              type="checkbox"
              checked={offered}
              disabled={busy}
              onChange={(e) => {
                const on = e.currentTarget.checked;
                void run(() => pictures.momentsOffered(on).then(setOffered));
              }}
            />
            Offer memories when photos show people
          </label>
          {(seen.described > 0 || seen.checkedForFaces > 0) && (
            <>
              <span>{remembers(seen)}</span>
              <button type="button" className="link-btn" disabled={busy} onClick={() => run(() => pictures.forget())}>
                Forget them
              </button>
            </>
          )}
          {ready && (
            <button type="button" className="link-btn" disabled={busy} onClick={() => run(() => pictures.removeVision().then(vision.reload))}>
              Remove the AI model for pictures
            </button>
          )}
        </footer>
      )}

      {at >= 0 && (
        <PictureViewer
          picture={visible[at]}
          canAsk={ready && !busy}
          onClose={() => setOpen(null)}
          onPrevious={at > 0 ? () => setOpen(visible[at - 1].path) : undefined}
          onNext={at < visible.length - 1 ? () => setOpen(visible[at + 1].path) : undefined}
        />
      )}
    </main>
  );
}

function remembers({ described, checkedForFaces }: Remembered): string {
  const what = [];
  if (described > 0) what.push(`descriptions of ${countOf(described, "picture")}`);
  if (checkedForFaces > 0) what.push(`where faces are in ${countOf(checkedForFaces, "photo")}, not whose they are`);
  return `TidyAI remembers ${what.join(", and ")}. This stays on this computer.`;
}

/** Progress, or a line of text until the first progress arrives. */
function Working() {
  return (
    <div className="working">
      <WorkProgress />
      <p className="small working-first" role="status">
        Working on it…
      </p>
    </div>
  );
}

interface TileProps {
  picture: PictureFile;
  selected: boolean;
  onToggle: (path: string) => void;
  onOpen: (path: string) => void;
}

function Tile({ picture: p, selected, onToggle, onOpen }: TileProps) {
  return (
    <li className="picture" data-selected={selected || undefined}>
      <button type="button" className="picture-open" aria-label={`Open ${p.name}`} onClick={() => onOpen(p.path)}>
        <Thumb path={p.path} />
      </button>
      <label className="picture-name" title={p.folder ? `${p.folder} / ${p.name}` : p.name}>
        <input type="checkbox" checked={selected} onChange={() => onToggle(p.path)} />
        <span className="truncate">{p.name}</span>
      </label>
    </li>
  );
}

export function GetVision({ vision, what = "pictures" }: { vision: ReturnType<typeof useVision>; what?: "pictures" | "videos" }) {
  const { download, downloading, error } = vision;
  const status = vision.status!;
  const left = status.totalBytes - status.downloadedBytes;
  return (
    <section className="card row" style={{ gap: 16, flexWrap: "wrap" }} aria-label="AI model for pictures">
      <span className="tile-icon">
        <Icon name="eye" size={20} />
      </span>
      <div className="stack spacer" style={{ gap: 6, minWidth: 260 }}>
        <h2 className="h2">Let TidyAI see your {what}</h2>
        <p className="small">
          Finding, naming and sorting {what} by what they show needs a second AI model that runs on this computer. The download is {formatBytes(left)}. Organizing by date and
          editing work without it.
        </p>
        {status.lowMemory && <p className="small warn">It is made for 8 GB of memory, so it may be slow here.</p>}
        {download && (
          <>
            <div className="row">
              <ProgressBar value={percentOf(download)} label="AI model for pictures" />
            </div>
            <span className="small">{describeDownload(download)}</span>
          </>
        )}
        {error && (
          <p className="error-text" role="alert">
            {error}
          </p>
        )}
      </div>
      {downloading ? (
        <button type="button" className="btn btn-sm" onClick={vision.pause}>
          <Icon name="pause" />
          Pause
        </button>
      ) : (
        <button type="button" className="btn btn-sm btn-primary" onClick={() => void vision.start()}>
          <Icon name="download" />
          {status.started ? "Continue download" : "Download"}
        </button>
      )}
    </section>
  );
}

interface FinishedProps {
  result: RunResult;
  action: Action;
  folder: string;
  onBack: () => void;
  onHistory: () => void;
}

function Finished({ result, action, folder, onBack, onHistory }: FinishedProps) {
  const { run, undone, undoing, error, undo } = useRun(result.runId);
  const copies = makesCopies(action);
  const bin = isMac ? "Trash" : "Recycle Bin";
  const n = countOf(result.moved, action.kind === "edit" || !copies ? "picture" : "file");
  const did = action.kind === "edit" ? `Saved copies of ${n}` : copies ? `Saved ${n}` : action.kind.startsWith("rename") ? `Renamed ${n}` : `Moved ${n}`;

  return (
    <main className="main">
      <section className="card done-card">
        <span className={`done-check${undone ? " undone" : ""}`}>
          <Icon name={undone ? "undo" : "check"} size={34} />
        </span>
        <h1 className="h1" style={{ fontSize: 28 }} role="status">
          {undone ? (copies ? `Undone. The new files are in the ${bin}.` : "Undone. Pictures are back where they were.") : `${result.stopped ? "Stopped. " : ""}${did}.`}
        </h1>
        {!undone && copies && <p className="muted">They are in “TidyAI copies” inside {result.folderName}. Your originals didn’t change.</p>}
        {!undone && result.skippedInUse > 0 && (
          <p className="muted">
            {countOf(result.skippedInUse, "picture")} {result.skippedInUse === 1 ? "was" : "were"} skipped. The list below shows why.
          </p>
        )}
        {error && (
          <p className="error-text" role="alert">
            {error}
          </p>
        )}
        <div className="row" style={{ flexWrap: "wrap", justifyContent: "center" }}>
          {!undone && result.moved > 0 && (
            <button type="button" className="btn btn-lg btn-undo" onClick={undo} disabled={undoing}>
              <Icon name="undo" />
              {undoing ? "Undoing…" : "Undo all changes"}
            </button>
          )}
          <ShowFiles run={run} folder={folder} />
          <button type="button" className="btn btn-lg btn-primary" onClick={onBack} disabled={undoing}>
            Back to pictures
          </button>
        </div>
        <button type="button" className="link-btn" onClick={onHistory}>
          View in History
        </button>
      </section>
      <ChangesCard run={run} />
    </main>
  );
}
