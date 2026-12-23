import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import { WorkProgress } from "../components/WorkProgress";
import { RequestBox, SuggestionCard } from "../components/ui";
import { countOf, errorText, tidy, undoProblem } from "../lib/service";
import type { PlanPreview, RunResult, Suggestion } from "../lib/types";

interface Props {
  result: RunResult;
  /** Files got new names and stayed where they were. */
  renamed: boolean;
  folder: string;
  onPreview: (plan: PlanPreview) => void;
  onHistory: () => void;
}

/** The end of a run. Undo stays right here, and every run is also in History. */
export function Done({ result, renamed, folder, onPreview, onHistory }: Props) {
  const [undone, setUndone] = useState(false);
  const [busy, setBusy] = useState(false);
  const [undoing, setUndoing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [more, setMore] = useState<Suggestion[]>([]);
  const headingRef = useRef<HTMLHeadingElement>(null);

  useEffect(() => headingRef.current?.focus(), [undone]);

  // Suggestions for the folder as it is now, after the run.
  useEffect(() => {
    tidy
      .suggestions(folder)
      .then(setMore)
      .catch(() => setMore([]));
  }, [folder, undone]);

  async function undo() {
    setUndoing(true);
    setError(null);
    try {
      const problem = undoProblem(await tidy.undoRun(result.runId));
      if (problem) setError(problem);
      else setUndone(true);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setUndoing(false);
    }
  }

  async function preview(s: Suggestion) {
    setError(null);
    setBusy(true);
    try {
      onPreview(await tidy.previewSuggestion(folder, s.id));
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  const verb = renamed ? "Renamed" : "Moved";
  return (
    <main className="main">
      <section className="card done-card">
        <span className={`done-check${undone ? " undone" : ""}`}>
          <Icon name={undone ? "undo" : "check"} size={34} />
        </span>
        <h1 className="h1" style={{ fontSize: 28, outline: "none" }} ref={headingRef} tabIndex={-1}>
          {undone
            ? "Undone. Files are back where they were."
            : `${result.stopped ? "Stopped. " : ""}${verb} ${countOf(result.moved, "file")}${result.newFolders > 0 ? ` into ${countOf(result.newFolders, "folder")}` : ""}.`}
        </h1>
        {!undone && result.skippedInUse > 0 && (
          <p className="muted">
            {countOf(result.skippedInUse, "file")} couldn’t be changed and {result.skippedInUse === 1 ? "was" : "were"} left as {result.skippedInUse === 1 ? "it was" : "they were"}. History shows why.
          </p>
        )}
        {error && (
          <p className="error-text" role="alert">
            {error}
          </p>
        )}
        {!undone && (
          <button type="button" className="btn btn-lg btn-undo" onClick={undo} disabled={undoing}>
            <Icon name="undo" />
            {undoing ? "Undoing…" : "Undo all changes"}
          </button>
        )}
        <div className="row" style={{ gap: 24 }}>
          <button type="button" className="link-btn" onClick={() => revealItemInDir(folder).catch(() => {})}>
            Open {result.folderName}
          </button>
          <button type="button" className="link-btn" onClick={onHistory}>
            View in History
          </button>
        </div>
      </section>

      {more.length > 0 && (
        <section className="stack" style={{ gap: 10 }} aria-labelledby="more-title">
          <h2 id="more-title" className="h2">
            More for {result.folderName}
          </h2>
          <div className="grid-3">
            {more.map((s) => (
              <SuggestionCard key={s.id} suggestion={s} onPick={() => preview(s)} disabled={busy} />
            ))}
          </div>
          {busy && <WorkProgress />}
        </section>
      )}

      <RequestBox folder={folder} folderName={result.folderName} onSubmit={async (text) => onPreview(await tidy.previewRequest(folder, text))} />
    </main>
  );
}
