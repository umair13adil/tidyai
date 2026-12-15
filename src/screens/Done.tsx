import { useEffect, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import { RequestBox, SuggestionCard } from "../components/ui";
import { tidy } from "../lib/service";
import type { PlanPreview, RunResult, Suggestion } from "../lib/types";

interface Props {
  result: RunResult;
  folderId: string;
  onPreview: (plan: PlanPreview) => void;
  onHistory: () => void;
}

const more: Suggestion[] = [
  { id: "group_by_month", title: "Group by month", detail: "Inside each new folder", readOnly: false },
  { id: "largest_files", title: "Show the largest files", detail: "Top 20 use 6.1 GB · read only", readOnly: true },
  { id: "rename_screenshots", title: "Rename screenshots by date", detail: "38 screenshots", readOnly: false },
];

/** The end of a run. Undo stays right here, and every run is also in History. */
export function Done({ result, folderId, onPreview, onHistory }: Props) {
  const [undone, setUndone] = useState(false);
  const [undoing, setUndoing] = useState(false);
  const headingRef = useRef<HTMLHeadingElement>(null);

  useEffect(() => headingRef.current?.focus(), [undone]);

  async function undo() {
    setUndoing(true);
    try {
      await tidy.undoRun(result.runId);
      setUndone(true);
    } finally {
      setUndoing(false);
    }
  }

  const verb = result.newFolders === 0 ? "Renamed" : "Moved";
  return (
    <main className="main">
      <section className="card done-card">
        <span className={`done-check${undone ? " undone" : ""}`}>
          <Icon name={undone ? "undo" : "check"} size={34} />
        </span>
        <h1 className="h1" style={{ fontSize: 28, outline: "none" }} ref={headingRef} tabIndex={-1}>
          {undone
            ? "Undone. Files are back where they were."
            : `${verb} ${result.moved.toLocaleString()} files${result.newFolders > 0 ? ` into ${result.newFolders} folders` : ""}.`}
        </h1>
        {!undone && result.skippedInUse > 0 && (
          <p className="muted">
            {result.skippedInUse} files were in use and were left where they were.
          </p>
        )}
        {!undone && (
          <button type="button" className="btn btn-lg btn-undo" onClick={undo} disabled={undoing}>
            <Icon name="undo" />
            {undoing ? "Undoing…" : "Undo all changes"}
          </button>
        )}
        <div className="row" style={{ gap: 24 }}>
          <button type="button" className="link-btn">
            Open {result.folderName}
          </button>
          <button type="button" className="link-btn" onClick={onHistory}>
            View in History
          </button>
        </div>
      </section>

      <section className="stack" style={{ gap: 10 }} aria-labelledby="more-title">
        <h2 id="more-title" className="h2">
          More for {result.folderName}
        </h2>
        <div className="grid-3">
          {more.map((s) => (
            <SuggestionCard key={s.id} suggestion={s} onPick={async () => onPreview(await tidy.previewSuggestion(folderId, s.id))} />
          ))}
        </div>
      </section>

      <RequestBox folderName={result.folderName} onSubmit={async (text) => onPreview(await tidy.previewRequest(folderId, text))} />
    </main>
  );
}
