import { useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { WorkProgress } from "../components/WorkProgress";
import { RequestBox, SuggestionCard } from "../components/ui";
import { countOf, errorText, formatBytes, tidy } from "../lib/service";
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
};

interface Props {
  folder: string;
  onPreview: (plan: PlanPreview) => void;
  onChangeFolder: () => void;
}

/** What's in a folder, worked out without the AI model, plus three suggestions. */
export function Snapshot({ folder, onPreview, onChangeFolder }: Props) {
  const [snap, setSnap] = useState<FolderSnapshot | null>(null);
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setSnap(null);
    setError(null);
    setSuggestions([]);
    tidy
      .scanFolder(folder)
      .then((s) => live && setSnap(s))
      .catch((err) => live && setError(errorText(err)));
    tidy
      .suggestions(folder)
      .then((s) => live && setSuggestions(s))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [folder]);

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
        <p className="muted">Looking through the folder…</p>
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
          <div className="small">{snap.path} · scanned just now</div>
        </div>
        <button type="button" className="btn" onClick={onChangeFolder}>
          Add folder
        </button>
      </header>

      <p style={{ fontSize: 17, lineHeight: "26px" }}>
        {snap.name} has <strong>{countOf(snap.files, "file")}</strong> using <strong>{formatBytes(snap.totalBytes)}</strong>. {snap.summary}
      </p>

      <div className="grid-3">
        <div className="stat">
          <div className="small">Files</div>
          <div className="value">{snap.files.toLocaleString()}</div>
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
      </section>
      )}

      <section className="stack" style={{ gap: 10 }} aria-labelledby="suggestions-title">
        <h2 id="suggestions-title" className="h2">
          Suggestions
        </h2>
        {error && (
          <p className="error-text" role="alert">
            {error}
          </p>
        )}
        {suggestions.length === 0 && (
          <p className="small">
            {snap.files === 0
              ? "There are no files directly in this folder. Add files to it, or choose another folder."
              : "Nothing to suggest here. This folder already looks tidy."}
          </p>
        )}
        <div className="grid-3">
          {suggestions.map((s) => (
            <SuggestionCard key={s.id} suggestion={s} onPick={() => pick(s)} disabled={busy} />
          ))}
        </div>
        {busy && <WorkProgress />}
      </section>

      <RequestBox folder={folder} folderName={snap.name} onSubmit={async (text) => onPreview(await tidy.previewRequest(folder, text))} />
    </main>
  );
}
