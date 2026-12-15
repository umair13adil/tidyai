import { useEffect, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import { countOf, errorText, tidy } from "../lib/service";
import type { PlanPreview, RunResult } from "../lib/types";

interface Props {
  plan: PlanPreview;
  onCancel: () => void;
  onApplied: (result: RunResult) => void;
}

/** Dry run of a plan. Nothing changes until Apply. */
export function Preview({ plan, onCancel, onApplied }: Props) {
  const [open, setOpen] = useState<Set<string>>(() => new Set(plan.groups.filter((g) => g.samples.length > 0).slice(0, 1).map((g) => g.folder)));
  const [applying, setApplying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const readOnly = plan.skill === "largest_files" || plan.skill === "oldest_files";
  const verb = plan.skill === "rename_screenshots" ? "rename" : "move";
  const recorded = useRef<string | null>(null);

  // A read-only result changes nothing, but it still goes to History so a
  // typed question leaves a record of what Tidy did with it.
  useEffect(() => {
    if (!readOnly || recorded.current === plan.id) return;
    recorded.current = plan.id;
    tidy.recordView(plan.id).catch(() => {});
  }, [plan.id, readOnly]);

  function toggle(folder: string) {
    setOpen((prev) => {
      const next = new Set(prev);
      if (next.has(folder)) next.delete(folder);
      else next.add(folder);
      return next;
    });
  }

  async function apply() {
    setApplying(true);
    setError(null);
    try {
      onApplied(await tidy.applyPlan(plan.id));
    } catch (err) {
      setError(errorText(err));
      setApplying(false);
    }
  }

  return (
    <main className="main" style={{ gap: 18 }}>
      <div className="stack" style={{ gap: 6 }}>
        <nav className="small" aria-label="Breadcrumb">
          <button type="button" className="link-btn" style={{ fontSize: 13 }} onClick={onCancel}>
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
            {verb === "rename" ? "Rename" : "Move"} <strong>{countOf(plan.moves, "file")}</strong>
            {plan.newFolders > 0 && (
              <>
                {" "}
                into <strong>{countOf(plan.newFolders, "new folder")}</strong>
              </>
            )}
            . {plan.unchanged > 0 && `${countOf(plan.unchanged, "file")} ${plan.unchanged === 1 ? "stays" : "stay"} where ${plan.unchanged === 1 ? "it is" : "they are"}. `}
            <strong>Nothing is deleted.</strong>
          </span>
        )}
      </div>

      <div className="tree-cols">
        {plan.newFolders > 0 && (
          <section className="card tree-col" aria-labelledby="before-title">
            <header>
              <h2 id="before-title" className="h2">
                Before
              </h2>
              <span className="small">{countOf(plan.beforeTotal, "file")}</span>
            </header>
            <ul style={{ listStyle: "none", margin: 0, padding: 0 }}>
              {plan.before.map((f) => (
                <li key={f.name} className="frow">
                  <Icon name="file" size={16} />
                  <span className="fname">{f.name}</span>
                  <span className="meta">{f.size}</span>
                </li>
              ))}
            </ul>
            <div className="small">and {(plan.beforeTotal - plan.before.length).toLocaleString()} more</div>
          </section>
        )}
        <section className="card tree-col" aria-labelledby="after-title">
          <header>
            <h2 id="after-title" className="h2">
              {readOnly ? "Results" : "After"}
            </h2>
            <span className="small">{readOnly ? "" : plan.newFolders > 0 ? `${plan.newFolders} new folders` : `${plan.moves} files`}</span>
          </header>
          <ul style={{ listStyle: "none", margin: 0, padding: 0 }}>
            {plan.groups.map((g) => {
              const expanded = open.has(g.folder);
              return (
                <li key={g.folder}>
                  <button type="button" className="frow group" aria-expanded={expanded} onClick={() => toggle(g.folder)} disabled={g.samples.length === 0}>
                    <Icon name={expanded ? "chev-down" : "chev-right"} size={16} />
                    <span className="fname">{g.folder}</span>
                    <span className="meta" style={{ fontWeight: 400 }}>
                      {countOf(g.count, "file")}
                    </span>
                  </button>
                  {expanded && (
                    <ul style={{ listStyle: "none", margin: 0, padding: 0 }}>
                      {g.samples.map((s) => (
                        <li key={s.name} className="frow child">
                          <Icon name="file" size={16} />
                          <span className="fname">{s.name}</span>
                          {s.note && <span className="meta">{s.note}</span>}
                        </li>
                      ))}
                    </ul>
                  )}
                </li>
              );
            })}
          </ul>
          {plan.unchanged > 0 && plan.newFolders > 0 && (
            <div className="small">
              {countOf(plan.unchanged, "file")} {plan.unchanged === 1 ? "stays" : "stay"} in {plan.folderName}
            </div>
          )}
        </section>
      </div>

      {plan.clashes.length > 0 && (
        <section className="card stack" style={{ gap: 8, padding: "16px 20px" }} aria-labelledby="clash-title">
          <div className="row" style={{ gap: 8 }}>
            <Icon name="info" size={18} className="warn-icon" />
            <h2 id="clash-title" className="h2">
              {plan.clashes.length} files share a name with another file
            </h2>
          </div>
          <p className="small">Tidy keeps both and adds a number to the moved file:</p>
          {plan.clashes.map((c) => (
            <div key={c.from} className="clash">
              <span>{c.from}</span>
              <span className="muted" aria-label="becomes">
                →
              </span>
              <strong>{c.to}</strong>
            </div>
          ))}
        </section>
      )}

      <div className="spacer" />
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      <div className="action-bar">
        <span className="small spacer">{readOnly ? "" : "Every change is recorded, so you can undo all of it later."}</span>
        {readOnly ? (
          <button type="button" className="btn btn-primary" onClick={onCancel}>
            Back to {plan.folderName}
          </button>
        ) : (
          <>
            <button type="button" className="btn" onClick={onCancel} disabled={applying}>
              Cancel
            </button>
            <button type="button" className="btn btn-primary" onClick={apply} disabled={applying || plan.moves === 0}>
              <Icon name="check" />
              {applying ? "Applying…" : `Apply ${plan.moves.toLocaleString()} ${verb === "rename" ? "renames" : "moves"}`}
            </button>
          </>
        )}
      </div>
    </main>
  );
}
