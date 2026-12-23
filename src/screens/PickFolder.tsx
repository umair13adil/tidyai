import { useEffect, useRef, useState } from "react";
import { Icon, Logo, type IconName } from "../components/Icon";
import { DownloadBar } from "../components/ui";
import { chooseFolder, errorText, tidy } from "../lib/service";
import type { SuggestedFolder } from "../lib/types";

const folderIcons: Record<string, IconName> = { downloads: "download", desktop: "desktop", documents: "file" };
const iconFor = (name: string): IconName => folderIcons[name.toLowerCase()] ?? "folder";
const isMac = /Mac/i.test(navigator.userAgent);

/** Second first-run step: one folder, asked for at the moment it is needed. Later it
    adds another folder, and `onCancel` goes back. */
export function PickFolder({ onPicked, onCancel }: { onPicked: (path: string) => void; onCancel?: () => void }) {
  const [folders, setFolders] = useState<SuggestedFolder[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [explainer, setExplainer] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    tidy
      .suggestedFolders()
      .then((list) => {
        setFolders(list);
        setSelected(list.find((f) => f.suggested)?.id ?? list[0]?.id ?? null);
      })
      .catch((err) => setError(errorText(err)));
  }, []);

  /** Adds the folder to TidyAI's allowed list, then opens it. */
  async function add(path: string) {
    setError(null);
    try {
      await tidy.addFolder(path);
      onPicked(path);
    } catch (err) {
      setExplainer(false);
      setError(errorText(err));
    }
  }

  async function chooseOther() {
    const path = await chooseFolder();
    if (path) await add(path);
  }

  const folder = folders.find((f) => f.id === selected);

  function useFolder() {
    if (!folder) return;
    // macOS shows its own prompt for Downloads, Desktop and Documents. An OS
    // prompt with no context gets denied, so TidyAI explains it first.
    if (isMac) setExplainer(true);
    else add(folder.path);
  }

  return (
    <main className="pick">
      <div className="row" style={{ gap: 10, fontSize: 17, fontWeight: 700 }}>
        <Logo size={28} />
        TidyAI
      </div>
      <div className="stack" style={{ gap: 8, paddingTop: 24 }}>
        <h1 className="h1">{onCancel ? "Add a folder" : "Which folder should TidyAI look at first?"}</h1>
        <p className="muted" style={{ fontSize: 16 }}>
          Pick one, or drop a folder on this window. You can add more later.
        </p>
      </div>
      <div className="grid-3" style={{ gap: 16 }} role="group" aria-label="Folders">
        {folders.map((f) => (
          <button key={f.id} type="button" className="folder-card" aria-pressed={selected === f.id} onClick={() => setSelected(f.id)}>
            <div className="row" style={{ width: "100%", justifyContent: "space-between" }}>
              <span className="tile-icon" style={{ width: 44, height: 44 }}>
                <Icon name={iconFor(f.name)} size={22} />
              </span>
              {f.suggested && <span className="pill">Suggested</span>}
            </div>
            <span className="name">{f.name}</span>
            <span className="small">{f.path}</span>
            <span className="muted" style={{ fontSize: 14 }}>
              {f.note}
            </span>
          </button>
        ))}
      </div>
      <div className="row">
        <button type="button" className="btn btn-primary" onClick={useFolder} disabled={!folder} style={{ padding: "0 28px" }}>
          Use {folder?.name ?? "this folder"}
        </button>
        <button type="button" className="btn" onClick={chooseOther}>
          <Icon name="folder" />
          Choose another folder…
        </button>
        {onCancel && (
          <button type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
        )}
      </div>
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      <p className="row small" style={{ gap: 8 }}>
        <Icon name="shield" size={16} />
        TidyAI only reads and moves files there after you approve a plan. Nothing is ever deleted.
      </p>
      <div className="spacer" />
      <DownloadBar />
      {explainer && folder && (
        <MacExplainer folderName={folder.name} onBack={() => setExplainer(false)} onContinue={() => add(folder.path)} />
      )}
    </main>
  );
}

function MacExplainer({ folderName, onBack, onContinue }: { folderName: string; onBack: () => void; onContinue: () => void }) {
  const continueRef = useRef<HTMLButtonElement>(null);
  useEffect(() => continueRef.current?.focus(), []);
  return (
    <div className="dialog-backdrop" onKeyDown={(e) => e.key === "Escape" && onBack()}>
      <div className="dialog" role="dialog" aria-modal="true" aria-labelledby="mac-title" aria-describedby="mac-text">
        <span className="tile-icon" style={{ width: 44, height: 44 }}>
          <Icon name="shield" size={22} />
        </span>
        <h2 id="mac-title" style={{ fontSize: 19, lineHeight: "26px" }}>
          macOS will ask if TidyAI can access {folderName}.
        </h2>
        <p id="mac-text" className="muted">
          TidyAI only reads and moves files there after you approve a plan. Click Allow on the next window.
        </p>
        <div className="row" style={{ justifyContent: "flex-end", gap: 10, paddingTop: 6 }}>
          <button type="button" className="btn" onClick={onBack}>
            Back
          </button>
          <button ref={continueRef} type="button" className="btn btn-primary" onClick={onContinue}>
            Continue
          </button>
        </div>
      </div>
    </div>
  );
}
