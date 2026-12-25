import { listen } from "@tauri-apps/api/event";
import { useEffect, useMemo, useState } from "react";
import { Icon } from "../components/Icon";
import { Thumb } from "../components/Thumb";
import { ProgressBar } from "../components/ui";
import type { PicturePreview } from "../lib/pictures";
import { countOf, errorText, reportUrl, tidy } from "../lib/service";
import type { PlanGroup, RunResult } from "../lib/types";

interface Props {
  /** The screen it belongs to. */
  section?: "Images" | "Videos";
  plan: PicturePreview;
  /** Makes new files and leaves the originals alone. */
  copies: boolean;
  onCancel: () => void;
  onApplied: (result: RunResult) => void;
}

const PAGE = 60;

/** Every change with its picture. Nothing happens until Apply. */
export function ImagesPreview({ section = "Images", plan, copies, onCancel, onApplied }: Props) {
  const [unticked, setUnticked] = useState<Set<number>>(new Set());
  const [applying, setApplying] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const sources = useMemo(() => new Map(plan.sources), [plan]);

  useEffect(() => {
    const stop = listen<{ done: number; total: number }>("run-progress", (e) => setProgress(e.payload));
    return () => void stop.then((f) => f());
  }, []);

  const total = plan.sources.length;
  const on = total - unticked.size;

  function tick(steps: number[], value: boolean) {
    setUnticked((prev) => {
      const next = new Set(prev);
      for (const s of steps) {
        if (value) next.delete(s);
        else next.add(s);
      }
      return next;
    });
  }

  async function apply() {
    setApplying(true);
    setError(null);
    try {
      onApplied(await tidy.applyPlan(plan.id, [...unticked], null));
    } catch (err) {
      setError(errorText(err));
      setApplying(false);
    }
  }

  return (
    <main className="main" style={{ gap: 18 }}>
      <div className="stack" style={{ gap: 6 }}>
        <nav className="small" aria-label="Breadcrumb">
          <button type="button" className="link-btn" style={{ fontSize: 13 }} onClick={onCancel} disabled={applying}>
            {section}
          </button>{" "}
          › {plan.folderName}
        </nav>
        <h1 className="h1">Preview: {plan.title}</h1>
      </div>
      <div className="banner">
        <Icon name="shield" size={20} />
        <span>
          {copies ? (
            <>
              TidyAI saves new files in “TidyAI copies”. <strong>Your originals stay as they are.</strong>
            </>
          ) : (
            <>
              Untick anything you want to leave alone. <strong>Nothing is deleted.</strong>
            </>
          )}
        </span>
      </div>
      {plan.note && <p className="small">{plan.note}</p>}

      {plan.groups.map((g) => (
        <Group key={g.folder} group={g} sources={sources} unticked={unticked} disabled={applying} onTick={tick} />
      ))}

      <p className="small">
        <a href={reportUrl(section)} target="_blank" rel="noreferrer">
          Report a problem with this result
        </a>
      </p>
      <div className="spacer" />
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      <div className="action-bar">
        {applying ? (
          <div className="spacer row" role="status">
            <span className="small" style={{ whiteSpace: "nowrap" }}>
              {progress ? `${progress.done.toLocaleString()} of ${progress.total.toLocaleString()} steps` : "Starting…"}
            </span>
            <ProgressBar value={progress ? Math.floor((progress.done / progress.total) * 100) : null} label="Applying changes" />
          </div>
        ) : (
          <span className="small spacer">You can undo all of it later.{!copies && plan.newFolders > 0 && " Folders left empty go to “_tidyAI_backup”."}</span>
        )}
        {applying ? (
          <button
            type="button"
            className="btn"
            disabled={stopping}
            onClick={() => {
              setStopping(true);
              tidy.stopRun().catch(() => setStopping(false));
            }}
          >
            {stopping ? "Stopping…" : "Stop"}
          </button>
        ) : (
          <>
            <button type="button" className="btn" onClick={onCancel}>
              Cancel
            </button>
            <button type="button" className="btn btn-primary" onClick={apply} disabled={on === 0}>
              <Icon name="check" />
              {copies ? `Save ${countOf(on, "file")}` : `Apply ${countOf(on, "change")}`}
            </button>
          </>
        )}
      </div>
    </main>
  );
}

interface GroupProps {
  group: PlanGroup;
  sources: Map<number, string>;
  unticked: Set<number>;
  disabled: boolean;
  onTick: (steps: number[], on: boolean) => void;
}

function Group({ group: g, sources, unticked, disabled, onTick }: GroupProps) {
  const [shown, setShown] = useState(PAGE);
  const steps = g.items.map((i) => i.step!);
  const on = steps.filter((s) => !unticked.has(s)).length;
  return (
    <section className="card stack" style={{ gap: 12, padding: "14px 18px" }} aria-label={g.folder}>
      <label className="choice">
        <input
          type="checkbox"
          checked={on > 0}
          ref={(el) => {
            if (el) el.indeterminate = on > 0 && on < steps.length;
          }}
          disabled={disabled}
          onChange={() => onTick(steps, on < steps.length)}
        />
        <strong className="spacer truncate">{g.folder}</strong>
        <span className="small">{on < steps.length ? `${on.toLocaleString()} of ${steps.length.toLocaleString()}` : countOf(steps.length, "file")}</span>
      </label>
      <ul className="change-grid">
        {g.items.slice(0, shown).map((i) => {
          const s = i.step!;
          return (
            <li key={s}>
              <label className="change" data-off={unticked.has(s) || undefined}>
                <input type="checkbox" checked={!unticked.has(s)} disabled={disabled} onChange={(e) => onTick([s], e.currentTarget.checked)} />
                <Thumb path={sources.get(s)!} max={160} />
                <span className="stack" style={{ minWidth: 0 }}>
                  <span className="change-name" title={i.name}>
                    {i.name}
                  </span>
                  {i.note && (
                    <span className="small truncate" title={i.note}>
                      {i.note}
                    </span>
                  )}
                </span>
              </label>
            </li>
          );
        })}
      </ul>
      {g.items.length > shown && (
        <button type="button" className="link-btn" onClick={() => setShown(shown + PAGE * 5)}>
          Show more ({(g.items.length - shown).toLocaleString()} left)
        </button>
      )}
    </section>
  );
}
