import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { listFiles, setFileView, type FileList, type FileOrder, type FileRow, type FileView } from "../lib/files";
import { countOf, errorText, formatBytes } from "../lib/service";
import { Icon, type IconName } from "./Icon";
import { Thumb } from "./Thumb";

const orders: { id: FileOrder; label: string }[] = [
  { id: "newest", label: "Newest first" },
  { id: "oldest", label: "Oldest first" },
  { id: "recently_opened", label: "Recently opened" },
  { id: "least_used", label: "Least used" },
  { id: "largest", label: "Largest first" },
  { id: "type", label: "Type" },
];

const views: { id: FileView; label: string; icon: IconName }[] = [
  { id: "list", label: "List", icon: "list" },
  { id: "details", label: "Details", icon: "details" },
  { id: "grid", label: "Grid", icon: "grid" },
  { id: "sections", label: "Sections", icon: "sections" },
];

const kindIcons: Record<string, IconName> = { Images: "image", Installers: "disk", Archives: "folder", Videos: "play", Audio: "music" };

/** How many files show at first, and with each "Show more". */
const PAGE = 120;

const isWindows = /Windows/i.test(navigator.userAgent);
const day = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
const date = (seconds: number | null) => (seconds === null ? "—" : day.format(seconds * 1000));
const extension = (name: string) => (/.\.([^.]{1,5})$/.exec(name)?.[1] ?? "file").toUpperCase();
const showInFolder = (f: FileRow) => void revealItemInDir(f.path).catch(() => {});
const place = (f: FileRow) => (f.folder ? `${f.folder} / ${f.name}` : f.name);

/** Every file in a folder and its subfolders, in the order and layout the user likes. */
export function FileBrowser({ folder }: { folder: string }) {
  const [list, setList] = useState<FileList | null>(null);
  const [view, setView] = useState<FileView | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Only the answer to the latest question counts.
  const asked = useRef(0);

  async function load(order: FileOrder | null, limit: number) {
    const mine = ++asked.current;
    setError(null);
    try {
      const next = await listFiles(folder, order, limit);
      if (asked.current !== mine) return;
      setList(next);
      setView((v) => v ?? next.view);
    } catch (err) {
      if (asked.current === mine) setError(errorText(err));
    }
  }

  useEffect(() => {
    void load(null, PAGE);
    return () => {
      asked.current++;
    };
  }, [folder]);

  function show(next: FileView) {
    setView(next);
    setFileView(next).catch(() => {});
  }

  const problem = error && (
    <p className="error-text" role="alert">
      {error}
    </p>
  );
  if (!list || !view) {
    return (
      problem || (
        <p className="muted" role="status">
          Listing files…
        </p>
      )
    );
  }

  const left = list.total - list.files.length;
  const note = orderNote(list);
  return (
    <section className="stack" style={{ gap: 14 }} aria-label="Files">
      <div className="row" style={{ flexWrap: "wrap", gap: 12 }}>
        <strong className="spacer">{countOf(list.total, "file")}</strong>
        <label className="row small" style={{ gap: 8 }}>
          Start with
          <select className="select" value={list.order} onChange={(e) => void load(e.currentTarget.value as FileOrder, PAGE)}>
            {orders.map((o) => (
              <option key={o.id} value={o.id}>
                {o.label}
              </option>
            ))}
          </select>
        </label>
        <div className="tabs" role="group" aria-label="View">
          {views.map((v) => (
            <button key={v.id} type="button" className="row" style={{ gap: 6 }} aria-pressed={view === v.id} onClick={() => show(v.id)}>
              <Icon name={v.icon} size={15} />
              {v.label}
            </button>
          ))}
        </div>
      </div>
      <p className="small">
        {note} Documents are read and changes are listed in this order too.
        {list.programFiles > 0 && ` ${countOf(list.programFiles, "file")} of apps and code projects ${list.programFiles === 1 ? "is" : "are"} not shown.`}
      </p>
      {problem}

      {view === "list" && <Rows files={list.files} order={list.order} />}
      {view === "details" && <Details files={list.files} order={list.order} />}
      {view === "grid" && <Tiles files={list.files} order={list.order} />}
      {view === "sections" &&
        list.sections.map((s) => {
          const files = list.files.filter((f) => f.section === s.label);
          return (
            files.length > 0 && (
              <section key={s.label} className="stack" style={{ gap: 10 }} aria-label={s.label}>
                <h2 className="h2 file-section">
                  {s.label} <span className="small">{countOf(s.count, "file")}</span>
                </h2>
                <Tiles files={files} order={list.order} />
              </section>
            )
          );
        })}

      {left > 0 && (
        <button type="button" className="btn" style={{ alignSelf: "center" }} onClick={() => void load(list.order, list.files.length + PAGE * 2)}>
          Show more ({left.toLocaleString()} left)
        </button>
      )}
    </section>
  );
}

/** What the order goes by, and where the system knows too little to be exact. */
function orderNote({ order, openedKnown }: FileList): string {
  const source = isWindows ? "Windows’ own list of recent files" : "your system’s own list of recent files";
  switch (order) {
    case "newest":
    case "oldest":
      return "By the date each file was created on this computer.";
    case "recently_opened":
      return openedKnown > 0
        ? `From ${source}, which only goes back so far. Files that are not on it come after, latest change first.`
        : `None of these files are on ${source}, so the latest changed ones come first.`;
    case "least_used":
      return `Longest since a file was added, changed or opened. Opening comes from ${source}, which only goes back so far.`;
    case "largest":
      return "By size.";
    case "type":
      return "By type, then by name.";
  }
}

/** The one fact the order is about. */
function fact(f: FileRow, order: FileOrder): string {
  switch (order) {
    case "newest":
    case "oldest":
      return date(f.created);
    case "recently_opened":
      return f.opened === null ? `Changed ${date(f.modified)}` : `Opened ${date(f.opened)}`;
    case "least_used":
      return date(Math.max(f.created, f.modified, f.opened ?? 0));
    case "largest":
      return formatBytes(f.sizeBytes);
    case "type":
      return extension(f.name);
  }
}

function Picture({ file: f, size }: { file: FileRow; size: number }) {
  if (f.picture) return <Thumb path={f.path} max={size > 40 ? 320 : 96} />;
  return (
    <span className="thumb file-kind">
      <Icon name={kindIcons[f.kind] ?? "file"} size={size > 40 ? 30 : 16} />
      {size > 40 && <span>{extension(f.name)}</span>}
    </span>
  );
}

interface FilesProps {
  files: FileRow[];
  order: FileOrder;
}

function Rows({ files, order }: FilesProps) {
  return (
    <ul className="card file-rows">
      {files.map((f) => (
        <li key={f.path}>
          <button type="button" className="file-row" title={`Show ${place(f)} in its folder`} onClick={() => showInFolder(f)}>
            <span className="file-icon">
              <Picture file={f} size={28} />
            </span>
            <span className="truncate file-name">{f.name}</span>
            <span className="small truncate spacer">{f.folder}</span>
            <span className="small file-fact">{fact(f, order)}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

function Details({ files, order }: FilesProps) {
  const by = (...on: FileOrder[]) => (on.includes(order) ? "sorted" : undefined);
  return (
    <div className="card file-table">
      <table>
        <thead>
          <tr>
            <th scope="col">Name</th>
            <th scope="col" className={by("type")}>
              Type
            </th>
            <th scope="col" className={by("largest")}>
              Size
            </th>
            <th scope="col" className={by("newest", "oldest")}>
              Created
            </th>
            <th scope="col">Changed</th>
            <th scope="col" className={by("recently_opened")}>
              Opened
            </th>
          </tr>
        </thead>
        <tbody>
          {files.map((f) => (
            <tr key={f.path}>
              <td>
                <button type="button" className="file-row" title={`Show ${place(f)} in its folder`} onClick={() => showInFolder(f)}>
                  <span className="file-icon">
                    <Picture file={f} size={28} />
                  </span>
                  <span className="stack" style={{ minWidth: 0 }}>
                    <span className="truncate file-name">{f.name}</span>
                    {f.folder && <span className="small truncate">{f.folder}</span>}
                  </span>
                </button>
              </td>
              <td className={by("type")}>{extension(f.name)}</td>
              <td className={by("largest")}>{formatBytes(f.sizeBytes)}</td>
              <td className={by("newest", "oldest")}>{date(f.created)}</td>
              <td>{date(f.modified)}</td>
              <td className={by("recently_opened")}>{date(f.opened)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Tiles({ files, order }: FilesProps) {
  return (
    <ul className="picture-grid">
      {files.map((f) => (
        <li key={f.path} className="picture">
          <button type="button" className="file-tile" title={`Show ${place(f)} in its folder`} onClick={() => showInFolder(f)}>
            <span className="file-tile-picture">
              <Picture file={f} size={148} />
            </span>
            <span className="stack file-tile-text">
              <span className="truncate file-name">{f.name}</span>
              <span className="small truncate">{fact(f, order)}</span>
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}
