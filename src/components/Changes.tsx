import { useCallback, useEffect, useState } from "react";
import { showFiles, showLabel } from "../lib/reveal";
import { countOf, errorText, tidy, undoProblem, useFilesChanged } from "../lib/service";
import type { Change, RunChanges } from "../lib/types";
import { Icon } from "./Icon";
import { Thumb } from "./Thumb";

/** How many files show at first, and with each "Show more". */
const FIRST = 20;
const MORE = 200;

const bin = /Mac/i.test(navigator.userAgent) ? "Trash" : "Recycle Bin";

/** What a run changed, read again after every change to files, and its undo. */
export function useRun(runId: string) {
  const [run, setRun] = useState<RunChanges | null>(null);
  const [undoing, setUndoing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => tidy.runChanges(runId).then(setRun, (err) => setError(errorText(err))), [runId]);
  useEffect(() => void load(), [load]);
  useFilesChanged(() => void load());

  async function undo() {
    setUndoing(true);
    setError(null);
    try {
      setError(undoProblem(await tidy.undoRun(runId)));
      await load();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setUndoing(false);
    }
  }

  return { run, undone: run?.undone ?? false, undoing, error, undo };
}

/** Shows the changed files selected in the file manager, as many as are in one folder. */
export function ShowFiles({ run, folder }: { run: RunChanges | null; folder: string }) {
  const [error, setError] = useState<string | null>(null);
  const now = (run?.changes ?? []).filter((c) => c.state === "done" || c.state === "undone").flatMap((c) => c.now ?? []);
  const together = now.filter((p) => parent(p) === parent(now[0])).slice(0, 100);
  return (
    <>
      <button
        type="button"
        className="btn btn-lg"
        onClick={() => {
          setError(null);
          showFiles(together.length > 0 ? together : [folder]).catch((err) => setError(errorText(err)));
        }}
      >
        <Icon name="folder" />
        {showLabel}
      </button>
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
    </>
  );
}

/** Every file of a run, before and after. */
export function ChangeList({ run }: { run: RunChanges }) {
  const [shown, setShown] = useState(FIRST);
  const [error, setError] = useState<string | null>(null);
  if (run.total === 0) return null;
  const left = Math.min(run.changes.length, run.total) - shown;
  return (
    <div className="stack" style={{ gap: 8 }}>
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      <ul className="changed-list" aria-label="Changed files">
        {run.changes.slice(0, shown).map((c, i) => (
          <Row key={i} change={c} folder={run.folder} onShow={(path) => showFiles([path]).then(() => setError(null), (err) => setError(errorText(err)))} />
        ))}
      </ul>
      {left > 0 && (
        <button type="button" className="link-btn" style={{ alignSelf: "flex-start" }} onClick={() => setShown(shown + MORE)}>
          Show more ({left.toLocaleString()} left)
        </button>
      )}
      {run.foldersAside > 0 && (
        <p className="small">
          {countOf(run.foldersAside, "folder")} left empty {run.foldersAside === 1 ? "is" : "are"} now in “_tidyAI_backup”. Undo brings {run.foldersAside === 1 ? "it" : "them"} back.
        </p>
      )}
      {left <= 0 && run.total > run.changes.length && <p className="small">and {countOf(run.total - run.changes.length, "more file")}</p>}
    </div>
  );
}

/** The list with a heading, for the screen after a run. */
export function ChangesCard({ run }: { run: RunChanges | null }) {
  if (!run || run.total === 0) return null;
  return (
    <section className="card stack" style={{ gap: 12 }} aria-labelledby="changed-title">
      <h2 id="changed-title" className="h2">
        {run.undone ? "What was undone" : "What changed"}
      </h2>
      <ChangeList run={run} />
    </section>
  );
}

function Row({ change: c, folder, onShow }: { change: Change; folder: string; onShow: (path: string) => void }) {
  const done = c.state === "done";
  const note = problem(c);
  return (
    <li className="changed">
      <span className="changed-picture">
        {c.thumb && c.now ? (
          <Thumb path={c.now} max={160} />
        ) : (
          <span className="thumb file-kind">
            <Icon name="file" size={20} />
          </span>
        )}
      </span>
      <div className="changed-sides">
        {c.kind === "new" ? (
          <div className="changed-side">
            <span className="small">New file</span>
            {c.from && <span className="small changed-text">from {name(c.from)}</span>}
          </div>
        ) : (
          <Side label="Before" path={c.from!} folder={folder} current={!done} />
        )}
        <Icon name="chev-right" size={16} />
        <Side label="After" path={c.to} folder={folder} current={done} />
        {note && <span className={`small changed-note${c.error ? " warn" : ""}`}>{note}</span>}
      </div>
      {c.now && (
        <button type="button" className="btn btn-sm" aria-label={`${showLabel}: ${name(c.now)}`} onClick={() => onShow(c.now!)}>
          <Icon name="folder" size={15} />
          {showLabel}
        </button>
      )}
    </li>
  );
}

function Side({ label, path, folder, current }: { label: string; path: string; folder: string; current: boolean }) {
  return (
    <div className="changed-side" data-current={current || undefined}>
      <span className="sr-only">{label}: </span>
      <span className="changed-text changed-name">{name(path)}</span>
      <span className="small changed-text">{place(path, folder)}</span>
    </div>
  );
}

/** What to say about a file that isn't simply changed. */
function problem(c: Change): string | null {
  switch (c.state) {
    case "skipped":
      return `${c.kind === "new" ? "Not made" : "Left as it was"}${c.error ? `: ${c.error}` : ""}`;
    case "pending":
      return "Not done";
    case "undone":
      return c.kind === "new" ? `Undone. The new file is in the ${bin}.` : "Put back";
    case "done":
      return c.error ?? (c.now ? null : "It has been moved, renamed or deleted since.");
  }
}

const cut = (path: string) => Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
const name = (path: string) => path.slice(cut(path) + 1);
const parent = (path: string) => path.slice(0, cut(path));

/** "Holiday / Beach" for a file in subfolders of the user's folder. */
function place(path: string, folder: string): string {
  const root = folder.replace(/[\\/]$/, "");
  const dir = parent(path);
  const inside = dir.startsWith(root) ? dir.slice(root.length) : dir;
  return [name(root) || root, ...inside.split(/[\\/]/).filter(Boolean)].join(" / ");
}
