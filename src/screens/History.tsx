import { useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { suggestionIcons } from "../components/ui";
import { tidy } from "../lib/service";
import type { HistoryRun } from "../lib/types";

/** Every run, newest first, each with its own Undo. */
export function History() {
  const [runs, setRuns] = useState<HistoryRun[] | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [undoing, setUndoing] = useState<string | null>(null);

  useEffect(() => {
    tidy.history().then((list) => {
      setRuns(list);
      setOpen(list.find((r) => r.status === "done" && r.day === "today")?.id ?? null);
    });
  }, []);

  async function undo(id: string) {
    setUndoing(id);
    try {
      await tidy.undoRun(id);
      setRuns(await tidy.history());
    } finally {
      setUndoing(null);
    }
  }

  const today = runs?.filter((r) => r.day === "today") ?? [];
  const earlier = runs?.filter((r) => r.day === "earlier") ?? [];

  return (
    <main className="main" style={{ gap: 20 }}>
      <div>
        <h1 className="h1">History</h1>
        <p className="muted" style={{ marginTop: 4 }}>
          Every change Tidy makes is recorded here. Undo puts files back where they were.
        </p>
      </div>
      {runs && runs.length === 0 && (
        <div className="card empty">
          <p className="h2">Nothing here yet</p>
          <p className="small">When you apply a plan, it shows up here with an Undo button.</p>
        </div>
      )}
      {[
        { label: "Today", list: today },
        { label: "Earlier", list: earlier },
      ]
        .filter((g) => g.list.length > 0)
        .map((g) => (
          <section key={g.label} className="stack" style={{ gap: 10 }} aria-label={g.label}>
            <h2 className="eyebrow">{g.label}</h2>
            {g.list.map((run) => (
              <RunRow
                key={run.id}
                run={run}
                expanded={open === run.id}
                onToggle={() => setOpen(open === run.id ? null : run.id)}
                onUndo={() => undo(run.id)}
                undoing={undoing === run.id}
              />
            ))}
          </section>
        ))}
    </main>
  );
}

function RunRow({ run, expanded, onToggle, onUndo, undoing }: { run: HistoryRun; expanded: boolean; onToggle: () => void; onUndo: () => void; undoing: boolean }) {
  const hasSteps = run.steps.length > 0;
  return (
    <article className="run">
      <div className="row" style={{ gap: 14 }}>
        <span className="tile-icon" style={{ width: 38, height: 38 }}>
          <Icon name={suggestionIcons[run.kind]} />
        </span>
        <div className="spacer" style={{ minWidth: 0 }}>
          {hasSteps ? (
            <button type="button" className="run-title" aria-expanded={expanded} onClick={onToggle}>
              {run.title}
            </button>
          ) : (
            <div className="run-title">{run.title}</div>
          )}
          <div className="small">
            {run.when} · {run.folderName} · {run.summary}
          </div>
        </div>
        {run.status === "done" && <span className="pill">Done</span>}
        {run.status === "read_only" && <span className="pill neutral">No changes</span>}
        {run.status === "undone" && <span className="pill warn">Undone {run.undoneOn}</span>}
        {run.status === "done" && (
          <button type="button" className="btn btn-sm" onClick={onUndo} disabled={undoing}>
            <Icon name="undo" />
            {undoing ? "Undoing…" : "Undo"}
          </button>
        )}
      </div>
      {expanded && hasSteps && (
        <div className="steps">
          {run.steps.map((s, i) => (
            <div key={i} className="step">
              <span className="op">{s.op}</span>
              <span>{s.detail}</span>
            </div>
          ))}
          {run.totalSteps > run.steps.length && (
            <button type="button" className="link-btn" style={{ fontSize: 13, alignSelf: "flex-start", paddingTop: 6 }}>
              Show all {run.totalSteps.toLocaleString()} steps
            </button>
          )}
        </div>
      )}
    </article>
  );
}
