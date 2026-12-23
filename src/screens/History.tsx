import { useCallback, useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { suggestionIcons } from "../components/ui";
import { countOf, errorText, tidy, undoProblem } from "../lib/service";
import type { HistoryRun, HistoryStep } from "../lib/types";

function startOfToday(): number {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  return d.getTime() / 1000;
}

function formatWhen(secs: number, today: number): string {
  const d = new Date(secs * 1000);
  const time = d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  if (secs >= today) return time;
  if (secs >= today - 86400) return `Yesterday, ${time}`;
  return `${d.toLocaleDateString(undefined, { month: "short", day: "numeric" })}, ${time}`;
}

function formatTime(secs: number): string {
  return new Date(secs * 1000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit", second: "2-digit" });
}

function summary(run: HistoryRun): string {
  if (run.status === "read_only") return "Looked only, nothing changed";
  if (run.status === "running") return "Didn’t finish. Undo puts back what moved.";
  if (run.kind === "pictures" || run.kind === "videos") return `${countOf(run.moved, "change")}${run.skipped > 0 ? ` · ${run.skipped} skipped` : ""}`;
  const verb = run.kind.startsWith("rename") ? "renamed" : "moved";
  const parts = [`${countOf(run.moved, "file")} ${verb}`];
  if (run.newFolders > 0) parts.push(`${countOf(run.newFolders, "new folder")}`);
  if (run.skipped > 0) parts.push(`${run.skipped} skipped`);
  return parts.join(" · ");
}

/** Every run, newest first, read from the journal on disk, each with its own Undo. */
export function History() {
  const [runs, setRuns] = useState<HistoryRun[] | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [undoing, setUndoing] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    const list = await tidy.history();
    setRuns(list);
    return list;
  }, []);

  useEffect(() => {
    load()
      .then((list) => setOpen(list[0]?.id ?? null))
      .catch((err) => {
        setRuns([]);
        setError(errorText(err));
      });
  }, [load]);

  async function undo(id: string) {
    setUndoing(id);
    setError(null);
    try {
      const problem = undoProblem(await tidy.undoRun(id));
      if (problem) setError(problem);
      await load();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setUndoing(null);
    }
  }

  const today = startOfToday();
  const todays = runs?.filter((r) => r.startedAt >= today) ?? [];
  const earlier = runs?.filter((r) => r.startedAt < today) ?? [];

  return (
    <main className="main" style={{ gap: 20 }}>
      <div>
        <h1 className="h1">History</h1>
        <p className="muted" style={{ marginTop: 4 }}>
          Every request and every change TidyAI makes is recorded here. Undo puts files back where they were.
        </p>
      </div>
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      {runs === null && <p className="muted">Loading…</p>}
      {runs && runs.length === 0 && (
        <div className="card empty">
          <p className="h2">Nothing here yet</p>
          <p className="small">When you apply a plan or ask TidyAI something, it shows up here with each step it took.</p>
        </div>
      )}
      {[
        { label: "Today", list: todays },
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
                today={today}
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

const stepNote: Record<HistoryStep["state"], string | null> = {
  pending: "not done",
  done: null,
  skipped: "skipped",
  undone: "undone",
};

interface RowProps {
  run: HistoryRun;
  today: number;
  expanded: boolean;
  onToggle: () => void;
  onUndo: () => void;
  undoing: boolean;
}

function RunRow({ run, today, expanded, onToggle, onUndo, undoing }: RowProps) {
  const canUndo = (run.status === "done" || run.status === "running") && run.moved + run.newFolders > 0;
  return (
    <article className="run">
      <div className="row" style={{ gap: 14 }}>
        <span className="tile-icon" style={{ width: 38, height: 38 }}>
          <Icon name={run.kind === "pictures" ? "image" : run.kind === "videos" ? "play" : (suggestionIcons[run.kind] ?? "file")} />
        </span>
        <div className="spacer" style={{ minWidth: 0 }}>
          <button type="button" className="run-title" aria-expanded={expanded} onClick={onToggle}>
            {run.title}
          </button>
          <div className="small">
            {formatWhen(run.startedAt, today)} · {run.folderName} · {summary(run)}
          </div>
        </div>
        {run.status === "done" && <span className="pill">Done</span>}
        {run.status === "running" && <span className="pill warn">Interrupted</span>}
        {run.status === "read_only" && <span className="pill neutral">No changes</span>}
        {run.status === "undone" && (
          <span className="pill warn">Undone {run.undoneAt ? formatWhen(run.undoneAt, today) : ""}</span>
        )}
        {canUndo && (
          <button type="button" className="btn btn-sm" onClick={onUndo} disabled={undoing}>
            <Icon name="undo" />
            {undoing ? "Undoing…" : "Undo"}
          </button>
        )}
      </div>
      {expanded && (
        <div className="run-detail">
          {run.trace.length > 0 && (
            <ol className="trace" aria-label="What TidyAI did">
              {run.trace.map((t, i) => (
                <li key={i}>
                  <span className="trace-label">{t.label}</span>
                  <span className="trace-detail">{t.detail}</span>
                  <span className="trace-time">{formatTime(t.at)}</span>
                </li>
              ))}
            </ol>
          )}
          {run.steps.length > 0 && (
            <div className="steps" aria-label="Steps">
              {run.steps.map((s, i) => (
                <div key={i} className={`step ${s.state}`}>
                  <span className="op">{s.op}</span>
                  <span className="spacer">{s.detail}</span>
                  {stepNote[s.state] && <span className="step-state">{stepNote[s.state]}</span>}
                  {s.error && <span className="small warn">{s.error}</span>}
                </div>
              ))}
              {run.totalSteps > run.steps.length && (
                <div className="small" style={{ paddingTop: 6 }}>
                  and {(run.totalSteps - run.steps.length).toLocaleString()} more steps
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </article>
  );
}
