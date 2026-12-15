import { useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { RequestBox, SuggestionCard } from "../components/ui";
import { formatBytes, tidy } from "../lib/service";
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
  folderId: string;
  onPreview: (plan: PlanPreview) => void;
  onChangeFolder: () => void;
}

/** What's in a folder, worked out without the AI model, plus three suggestions. */
export function Snapshot({ folderId, onPreview, onChangeFolder }: Props) {
  const [snap, setSnap] = useState<FolderSnapshot | null>(null);
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setSnap(null);
    tidy.scanFolder(folderId).then(setSnap);
    tidy.suggestions(folderId).then(setSuggestions);
  }, [folderId]);

  async function pick(s: Suggestion) {
    setBusy(true);
    try {
      onPreview(await tidy.previewSuggestion(folderId, s.id));
    } finally {
      setBusy(false);
    }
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
          Change folder
        </button>
      </header>

      <p style={{ fontSize: 17, lineHeight: "26px" }}>
        {snap.name} has <strong>{snap.files.toLocaleString()} files</strong> using <strong>{formatBytes(snap.totalBytes)}</strong>. {snap.summary}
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
          <div className="value">{snap.oldest}</div>
        </div>
      </div>

      <section className="card stack" style={{ gap: 14 }} aria-labelledby="types-title">
        <h2 id="types-title" className="h2">
          What is in here
        </h2>
        <div className="type-bar" aria-hidden="true">
          {snap.byType.map((t) => (
            <div key={t.label} style={{ width: `${(t.count / total) * 100}%`, background: typeColors[t.label] ?? "#CBD5E1" }} />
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

      <section className="stack" style={{ gap: 10 }} aria-labelledby="suggestions-title">
        <h2 id="suggestions-title" className="h2">
          Suggestions
        </h2>
        <div className="grid-3">
          {suggestions.map((s) => (
            <SuggestionCard key={s.id} suggestion={s} onPick={() => pick(s)} disabled={busy} />
          ))}
        </div>
      </section>

      <RequestBox folderName={snap.name} onSubmit={async (text) => onPreview(await tidy.previewRequest(folderId, text))} />
    </main>
  );
}
