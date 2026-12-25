import { useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { FileBrowser } from "../components/FileBrowser";
import { WorkProgress } from "../components/WorkProgress";
import { RequestBox, SuggestionLists } from "../components/ui";
import { canAsk, countOf, describeScan, errorText, formatBytes, tidy, useModelStatus } from "../lib/service";
import type { FolderSnapshot, PlanPreview, Suggestion } from "../lib/types";

const typeColors: Record<string, string> = {
  Images: "#0F766E",
  PDFs: "#14B8A6",
  Installers: "#5EEAD4",
  Documents: "#B45309",
  Archives: "#F59E0B",
  Videos: "#475569",
  Audio: "#94A3B8",
  Other: "#CBD5E1",
  "Apps and projects": "#A8A29E",
};

interface Props {
  folder: string;
  onPreview: (plan: PlanPreview) => void;
  onChangeFolder: () => void;
  onRescan: () => void;
}

/**
 * What is in a folder and its subfolders, worked out without the AI model. The
 * suggestions show at once in a fixed order. The model then picks the ones that
 * matter most.
 */
export function Snapshot({ folder, onPreview, onChangeFolder, onRescan }: Props) {
  const [snap, setSnap] = useState<FolderSnapshot | null>(null);
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const [overview, setOverview] = useState<string | null>(null);
  const [advice, setAdvice] = useState<"none" | "asking" | "done">("none");
  const [found, setFound] = useState(0);
  const modelReady = canAsk(useModelStatus());
  const [tab, setTab] = useState<"overview" | "files">("overview");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setSnap(null);
    setError(null);
    setSuggestions([]);
    setOverview(null);
    setAdvice("none");
    setFound(0);
    setTab("overview");
    const progress = tidy.onScanProgress((n) => live && setFound(n));
    tidy
      .scanFolder(folder)
      .then((s) => {
        if (!live) return;
        setSnap(s);
        setSuggestions(s.suggestions);
      })
      .catch((err) => live && setError(errorText(err)));
    return () => {
      live = false;
      progress.then((stop) => stop()).catch(() => {});
    };
  }, [folder]);

  // Once the folder is scanned, and again if a model gets ready later.
  const scanned = snap?.path === folder && snap.suggestions.length > 1;
  useEffect(() => {
    if (!scanned || !modelReady) return;
    let live = true;
    setAdvice("asking");
    tidy
      .recommend(folder)
      .then((r) => {
        if (!live) return;
        setSuggestions(r.suggestions);
        setOverview(r.overview);
        setAdvice(r.suggestions.some((s) => s.reason) ? "done" : "none");
      })
      // The suggestions in fixed order are already there.
      .catch(() => live && setAdvice("none"));
    return () => {
      live = false;
    };
  }, [folder, scanned, modelReady]);

  async function pick(s: Suggestion) {
    setBusy(true);
    setError(null);
    try {
      onPreview(await tidy.previewSuggestion(folder, s.id));
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  if (!snap && error) {
    return (
      <main className="main">
        <div className="card empty">
          <p className="h2">TidyAI can’t read this folder</p>
          <p className="small">{error}</p>
          <button type="button" className="btn" onClick={onChangeFolder}>
            Choose another folder
          </button>
        </div>
      </main>
    );
  }

  if (!snap) {
    return (
      <main className="main" aria-busy="true">
        <p className="muted" role="status">
          Looking through the folder and its subfolders…{found > 0 && ` ${countOf(found, "file")} so far`}
        </p>
      </main>
    );
  }

  const total = snap.byType.reduce((n, t) => n + t.count, 0);
  return (
    <main className="main">
      <header className="row" style={{ gap: 14 }}>
        <span className="tile-icon lg">
          <Icon name="folder" size={24} />
        </span>
        <div className="spacer">
          <h1 className="h1">{snap.name}</h1>
          <div className="small">{snap.path} · {describeScan(snap)}</div>
        </div>
        <button type="button" className="btn" title="Look through the folder again (F5)" disabled={busy} onClick={onRescan}>
          <Icon name="rescan" size={16} />
          Rescan
        </button>
        <button type="button" className="btn" onClick={onChangeFolder}>
          Add folder
        </button>
      </header>

      {snap.files > 0 && (
        <div className="tabs" role="group" aria-label="What to show" style={{ alignSelf: "flex-start" }}>
          <button type="button" aria-pressed={tab === "overview"} onClick={() => setTab("overview")}>
            Overview
          </button>
          <button type="button" aria-pressed={tab === "files"} onClick={() => setTab("files")}>
            Files
          </button>
        </div>
      )}

      {tab === "files" && <FileBrowser folder={folder} />}
      {/* Only hidden, so a request being typed or worked on is kept. */}
      <div style={{ display: tab === "overview" ? "contents" : "none" }}>
        <p style={{ fontSize: 17, lineHeight: "26px" }}>
          {snap.name} has <strong>{countOf(snap.files, "file")}</strong>
          {snap.folders > 0 && ` in ${countOf(snap.folders, "subfolder")}`} using <strong>{formatBytes(snap.totalBytes)}</strong>. {snap.summary}
        </p>

        <div className="grid-3">
          <div className="stat">
            <div className="small">Files</div>
            <div className="value">{snap.files.toLocaleString()}</div>
            {snap.folders > 0 && <div className="small">{snap.loose.toLocaleString()} not in a subfolder</div>}
          </div>
          <div className="stat">
            <div className="small">Size</div>
            <div className="value">{formatBytes(snap.totalBytes)}</div>
          </div>
          <div className="stat">
            <div className="small">Oldest file</div>
            <div className="value">{snap.oldest ?? "—"}</div>
          </div>
        </div>

        {snap.files > 0 && (
        <section className="card stack" style={{ gap: 14 }} aria-labelledby="types-title">
          <h2 id="types-title" className="h2">
            What is in here
          </h2>
          <div className="type-bar" aria-hidden="true">
            {snap.byType.map((t) => (
              <div key={t.label} style={{ width: `${total ? (t.count / total) * 100 : 0}%`, background: typeColors[t.label] ?? "#CBD5E1" }} />
            ))}
          </div>
          <ul className="legend" style={{ listStyle: "none", margin: 0, padding: 0 }}>
            {snap.byType.map((t) => (
              <li key={t.label} className="legend-item">
                <span className="swatch" style={{ background: typeColors[t.label] ?? "#CBD5E1" }} />
                <span>{t.label}</span>
                <span className="muted">{t.count.toLocaleString()}</span>
              </li>
            ))}
          </ul>
          {snap.note && <p className="small">{snap.note}</p>}
        </section>
        )}

        <section className="stack" style={{ gap: 10 }} aria-labelledby="suggestions-title">
          <h2 id="suggestions-title" className="h2">
            Recommended next steps
          </h2>
          {suggestions.length > 0 && (
            <p className="small" role="status">
              {advice === "asking"
                ? "Picked from the types of files found. The AI model on this computer is now looking at the file and folder names to choose better. You don’t have to wait."
                : advice === "done"
                  ? (overview ?? "Chosen by the AI model on this computer.")
                  : "Picked from the types of files found."}
            </p>
          )}
          {error && (
            <p className="error-text" role="alert">
              {error}
            </p>
          )}
          {suggestions.length === 0 && (
            <p className="small">
              {snap.files === 0
                ? "There are no files in this folder or its subfolders. Add files to it, or choose another folder."
                : "Nothing to suggest here. This folder already looks tidy."}
            </p>
          )}
          <SuggestionLists suggestions={suggestions} onPick={pick} disabled={busy} />
          {advice === "done" && <p className="small">The AI model can be wrong. You see every change before it happens.</p>}
          {busy && <WorkProgress />}
        </section>

        <RequestBox folder={folder} folderName={snap.name} onSubmit={async (text) => onPreview(await tidy.previewRequest(folder, text))} />
      </div>
    </main>
  );
}
