import { useEffect, useRef, useState } from "react";
import { ChangesCard, ShowFiles, useRun } from "../components/Changes";
import { Icon } from "../components/Icon";
import { WorkProgress } from "../components/WorkProgress";
import { RequestBox, SuggestionLists } from "../components/ui";
import { countOf, errorText, tidy } from "../lib/service";
import type { PlanPreview, RunResult, Suggestion } from "../lib/types";

interface Props {
  result: RunResult;
  /** Files got new names and stayed where they were. */
  renamed: boolean;
  folder: string;
  onPreview: (plan: PlanPreview) => void;
  onBack: () => void;
  onHistory: () => void;
}

/** The end of a run. Undo stays right here, and every run is also in History. */
export function Done({ result, renamed, folder, onPreview, onBack, onHistory }: Props) {
  const { run, undone, undoing, error: undoError, undo } = useRun(result.runId);
  const [busy, setBusy] = useState(false);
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
            {countOf(result.skippedInUse, "file")} couldn’t be changed and {result.skippedInUse === 1 ? "was" : "were"} left as {result.skippedInUse === 1 ? "it was" : "they were"}. The list below shows why.
          </p>
        )}
        {(undoError ?? error) && (
          <p className="error-text" role="alert">
            {undoError ?? error}
          </p>
        )}
        <div className="row" style={{ flexWrap: "wrap", justifyContent: "center" }}>
          {!undone && (
            <button type="button" className="btn btn-lg btn-undo" onClick={undo} disabled={undoing}>
              <Icon name="undo" />
              {undoing ? "Undoing…" : "Undo all changes"}
            </button>
          )}
          <ShowFiles run={run} folder={folder} />
          <button type="button" className="btn btn-lg btn-primary" onClick={onBack} disabled={undoing}>
            Back to {result.folderName}
          </button>
        </div>
        <button type="button" className="link-btn" onClick={onHistory}>
          View in History
        </button>
      </section>
      <ChangesCard run={run} />

      {more.length > 0 && (
        <section className="stack" style={{ gap: 10 }} aria-labelledby="more-title">
          <h2 id="more-title" className="h2">
            More for {result.folderName}
          </h2>
          <SuggestionLists suggestions={more} onPick={preview} disabled={busy} />
          {busy && <WorkProgress />}
        </section>
      )}

      <RequestBox folder={folder} folderName={result.folderName} onSubmit={async (text) => onPreview(await tidy.previewRequest(folder, text))} />
    </main>
  );
}
