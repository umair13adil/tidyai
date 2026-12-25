import { listen } from "@tauri-apps/api/event";
import { useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import { NamingStyle } from "../components/NamingStyle";
import { ProgressBar } from "../components/ui";
import { countOf, errorText, reportUrl, tidy } from "../lib/service";
import type { NamingStyle as Style, PlanGroup, PlanItem, PlanPreview, RunResult } from "../lib/types";

interface Props {
  plan: PlanPreview;
  onCancel: () => void;
  onApplied: (result: RunResult) => void;
  onRestyled: (plan: PlanPreview) => void;
}

/** How many files a group shows at first, and adds with each "Show more". */
const PAGE = 100;

/** Dry run of a plan. Every file is listed, and nothing changes until Apply. */
export function Preview({ plan, onCancel, onApplied, onRestyled }: Props) {
  const [open, setOpen] = useState<Set<string>>(() => new Set(plan.groups.slice(0, 1).map((g) => g.folder)));
  const [unticked, setUnticked] = useState<Set<number>>(new Set());
  const [skipClashes, setSkipClashes] = useState(plan.skipClashes);
  const [applying, setApplying] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [restyling, setRestyling] = useState(false);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const readOnly = plan.skill === "largest_files" || plan.skill === "oldest_files";
  const verb = plan.skill === "rename_screenshots" || plan.skill === "rename_by_content" ? "rename" : "move";
  const duplicates = plan.skill === "find_duplicates";
  const aside = duplicates || plan.skill === "installers_aside";
  const recorded = useRef<string | null>(null);

  // A read-only result changes nothing, but it still goes to History so a
  // typed question leaves a record of what TidyAI did with it.
  useEffect(() => {
    if (!readOnly || recorded.current === plan.id) return;
    recorded.current = plan.id;
    tidy.recordView(plan.id).catch(() => {});
  }, [plan.id, readOnly]);

  useEffect(() => {
    const stop = listen<{ done: number; total: number }>("run-progress", (e) => setProgress(e.payload));
    return () => void stop.then((f) => f());
  }, []);

  const clashes = useMemo(() => plan.groups.flatMap((g) => g.items).filter((i) => i.clash), [plan]);
  const included = (i: PlanItem) => i.step !== undefined && !unticked.has(i.step) && !(skipClashes && i.clash);
  const files = plan.groups.reduce((n, g) => n + g.items.filter(included).length, 0);
  const folders = plan.groups.filter((g) => g.items.some(included)).length;
  const left = plan.beforeTotal - files;

  function toggle(folder: string) {
    setOpen((prev) => {
      const next = new Set(prev);
      if (next.has(folder)) next.delete(folder);
      else next.add(folder);
      return next;
    });
  }

  function tick(items: PlanItem[], on: boolean) {
    setUnticked((prev) => {
      const next = new Set(prev);
      for (const { step } of items) {
        if (step === undefined) continue;
        if (on) next.delete(step);
        else next.add(step);
      }
      return next;
    });
  }

  async function restyle(style: Style) {
    setRestyling(true);
    setError(null);
    try {
      const itemsOf = (p: PlanPreview) => p.groups.flatMap((g) => g.items);
      // Steps can shift, so unticked files are found again by their old name.
      const left = new Set(itemsOf(plan).filter((i) => i.step !== undefined && unticked.has(i.step)).map((i) => i.note));
      const next = await tidy.restyleNames(plan.id, style);
      setUnticked(new Set(itemsOf(next).filter((i) => left.has(i.note)).map((i) => i.step!)));
      onRestyled(next);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setRestyling(false);
    }
  }

  async function apply() {
    setApplying(true);
    setError(null);
    try {
      const excluded = plan.groups.flatMap((g) => g.items.filter((i) => !included(i)).map((i) => i.step!));
      onApplied(await tidy.applyPlan(plan.id, excluded, clashes.length > 0 ? skipClashes : null));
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
            {plan.folderName}
          </button>{" "}
          › {plan.label}
        </nav>
        <h1 className="h1">{readOnly ? plan.title : `Preview: ${plan.title.charAt(0).toLowerCase()}${plan.title.slice(1)}`}</h1>
      </div>

      <div className="banner">
        <Icon name={readOnly ? "eye" : "shield"} size={20} />
        {readOnly ? (
          <span>
            This only looks. <strong>Nothing will change.</strong>
          </span>
        ) : (
          <span>
            {verb === "rename" ? "Rename" : "Move"} <strong>{countOf(files, "file")}</strong>
            {aside && " to one folder to review"}
            {verb === "move" && !aside && (
              <>
                {" "}
                into <strong>{countOf(folders, "folder")}</strong>
              </>
            )}
            . {left > 0 && `${countOf(left, "file")} ${left === 1 ? "stays" : "stay"} as ${left === 1 ? "it is" : "they are"}. `}
            <strong>Nothing is deleted.</strong>
          </span>
        )}
      </div>

      {plan.note && <p className="small">{plan.note}</p>}
      {plan.naming && <NamingStyle style={plan.naming} disabled={applying || restyling} onChange={restyle} />}

      {clashes.length > 0 && (
        <fieldset className="card stack" style={{ gap: 8, padding: "16px 20px", margin: 0 }} disabled={applying}>
          <legend className="sr-only">Files that share a name</legend>
          <div className="row" style={{ gap: 8 }}>
            <Icon name="info" size={18} className="warn-icon" />
            <h2 className="h2">
              {clashes.length === 1 ? "1 file shares a name with another file" : `${clashes.length.toLocaleString()} files share a name with another file`}
            </h2>
          </div>
          <label className="choice">
            <input type="radio" name="clash" checked={!skipClashes} onChange={() => setSkipClashes(false)} />
            Keep both and add a number to the new name
          </label>
          <label className="choice">
            <input type="radio" name="clash" checked={skipClashes} onChange={() => setSkipClashes(true)} />
            Skip {clashes.length === 1 ? "this file" : "these files"}
          </label>
        </fieldset>
      )}

      <section className="card tree-col" aria-labelledby="after-title">
        <header>
          <h2 id="after-title" className="h2">
            {readOnly ? "Results" : verb === "rename" ? "New names" : duplicates ? "Kept files, with their extra copies below" : "Where files go"}
          </h2>
          {!readOnly && <span className="small">Untick anything you want to leave alone</span>}
        </header>
        <ul style={{ listStyle: "none", margin: 0, padding: 0 }}>
          {plan.groups.map((g) => (
            <Group
              key={g.folder}
              group={g}
              open={open.has(g.folder)}
              onToggle={() => toggle(g.folder)}
              included={included}
              locked={(i) => applying || (skipClashes && i.clash)}
              onTick={tick}
              readOnly={readOnly}
            />
          ))}
        </ul>
      </section>

      {plan.fromAi && (
        <p className="small">
          {plan.naming ? "The AI model on this computer read these documents" : "The AI model on this computer picked this task from your words"}, and it can be wrong. Check the list first.{" "}
          <a href={reportUrl(plan.label)} target="_blank" rel="noreferrer">
            Report a problem with this result
          </a>
        </p>
      )}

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
          <span className="small spacer">{readOnly ? "" : `Every change is recorded, so you can undo all of it later.${verb === "rename" ? "" : " Folders left empty go to “_tidyAI_backup”."}`}</span>
        )}
        {readOnly ? (
          <button type="button" className="btn btn-primary" onClick={onCancel}>
            Back to {plan.folderName}
          </button>
        ) : applying ? (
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
            <button type="button" className="btn btn-primary" onClick={apply} disabled={files === 0}>
              <Icon name="check" />
              {`Apply ${files.toLocaleString()} ${verb}${files === 1 ? "" : "s"}`}
            </button>
          </>
        )}
      </div>
    </main>
  );
}

interface GroupProps {
  group: PlanGroup;
  open: boolean;
  onToggle: () => void;
  included: (i: PlanItem) => boolean;
  locked: (i: PlanItem) => boolean;
  onTick: (items: PlanItem[], on: boolean) => void;
  readOnly: boolean;
}

function Group({ group: g, open, onToggle, included, locked, onTick, readOnly }: GroupProps) {
  const [shown, setShown] = useState(PAGE);
  const on = g.items.filter(included).length;
  const rest = g.items.length - shown;
  const free = g.items.filter((i) => !locked(i));
  return (
    <li>
      <div className="row" style={{ gap: 8 }}>
        {!readOnly && (
          <span className="frow">
            <input
              type="checkbox"
              aria-label={`All files in ${g.folder}`}
              checked={on > 0}
              ref={(el) => {
                if (el) el.indeterminate = on > 0 && on < g.items.length;
              }}
              disabled={free.length === 0}
              onChange={() => onTick(free, !free.every(included))}
            />
          </span>
        )}
        <button type="button" className="frow group" aria-expanded={open} onClick={onToggle}>
          <Icon name={open ? "chev-down" : "chev-right"} size={16} />
          <span className="fname">{g.folder}</span>
          <span className="meta" style={{ fontWeight: 400 }}>
            {on < g.items.length && !readOnly ? `${on.toLocaleString()} of ` : ""}
            {countOf(g.count, "file")}
          </span>
        </button>
      </div>
      {open && (
        <ul style={{ listStyle: "none", margin: 0, padding: 0 }}>
          {g.items.slice(0, shown).map((i, n) => {
            const label = (
              <>
                <span className="fname" title={i.name}>
                  {i.name}
                </span>
                {i.note && (
                  <span className="meta" title={i.note}>
                    {i.note}
                  </span>
                )}
              </>
            );
            return (
              <li key={i.step ?? n}>
                {readOnly ? (
                  <div className="frow child">
                    <Icon name="file" size={16} />
                    {label}
                  </div>
                ) : (
                  <label className={`frow child${included(i) ? "" : " off"}`}>
                    <input type="checkbox" checked={included(i)} disabled={locked(i)} onChange={(e) => onTick([i], e.currentTarget.checked)} />
                    {label}
                  </label>
                )}
              </li>
            );
          })}
          {rest > 0 && (
            <li className="frow child">
              <button type="button" className="link-btn" onClick={() => setShown(shown + PAGE * 5)}>
                Show {Math.min(rest, PAGE * 5).toLocaleString()} more
              </button>
              <span className="meta">{rest.toLocaleString()} not shown yet</span>
            </li>
          )}
        </ul>
      )}
    </li>
  );
}
