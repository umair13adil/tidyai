import { useCallback, useEffect, useState } from "react";
import { describeDownload, describeHardware, errorText, formatBytes, percentOf, tidy, useModelStatus } from "../lib/service";
import type { LibraryModel, ModelLibrary as Library } from "../lib/types";
import { Icon } from "./Icon";
import { ProgressBar } from "./ui";

/** Loads the model library and keeps the download progress in it up to date. */
export function useModelLibrary() {
  const status = useModelStatus();
  const [library, setLibrary] = useState<Library | null>(null);
  const reload = useCallback(() => tidy.modelLibrary().then(setLibrary), []);

  useEffect(() => {
    reload().catch(() => {});
  }, [reload, status.state]);

  useEffect(() => {
    const stop = tidy.onDownload((download) => {
      setLibrary((l) => l && { ...l, download });
      // A finished or paused download changes which files are on the disk.
      if (!download || download.paused || download.error) reload().catch(() => {});
    });
    return () => void stop.then((f) => f());
  }, [reload]);

  return { library, reload };
}

/** Models TidyAI offers: download, switch between them, or remove one. */
export function ModelLibrary({ onChanged }: { onChanged?: () => void }) {
  const { library, reload } = useModelLibrary();
  const [confirm, setConfirm] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function act(action: () => Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await action();
      await reload();
      onChanged?.();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
      setConfirm(null);
    }
  }

  if (!library) return <p className="small">Checking this computer…</p>;
  const { hardware, recommendation, download } = library;
  const downloading = download !== null && !download.paused && !download.error;

  return (
    <div className="stack" style={{ gap: 12 }}>
      <div className="setup-line">
        <Icon name="chip" size={20} />
        <span className="small">
          <strong>{describeHardware(hardware)}.</strong> {recommendation.reason}
        </span>
      </div>
      <ul className="model-list" aria-label="AI models">
        {library.models.map((m) => {
          const d = download?.id === m.id ? download : null;
          return (
            <li key={m.id} className="model-row" data-in-use={m.inUse || undefined}>
              <div className="spacer stack" style={{ gap: 4, minWidth: 0 }}>
                <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
                  <strong>{m.name}</strong>
                  <span className="small">{formatBytes(m.sizeBytes)}</span>
                  {m.inUse && <span className="pill">In use</span>}
                  {m.recommended && <span className="pill neutral">Recommended</span>}
                </div>
                <span className="small">{m.warning ?? m.summary}</span>
                {d && !d.error && (
                  <>
                    <div className="row">
                      <ProgressBar value={percentOf(d)} label={`${m.name} download`} />
                    </div>
                    <span className="small">{describeDownload(d)}</span>
                  </>
                )}
                {d?.error && (
                  <span className="error-text" role="alert">
                    {d.error}
                  </span>
                )}
                {confirm === m.id && <span className="small">Remove {m.name}? You can download it again later.</span>}
              </div>
              <div className="row model-actions">{actions(m, d !== null && downloading)}</div>
            </li>
          );
        })}
      </ul>
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      <p className="small">
        {library.usedBytes > 0 && `Downloaded models use ${formatBytes(library.usedBytes)}. `}
        {hardware.freeBytes !== null && `${formatBytes(hardware.freeBytes)} free on this drive.`}
      </p>
      <label className="choice">
        <input type="checkbox" checked={library.useGpu} disabled={busy} onChange={(e) => void act(() => tidy.setUseGpu(e.target.checked))} />
        Use the graphics card when possible
      </label>
    </div>
  );

  function actions(m: LibraryModel, active: boolean) {
    if (confirm === m.id) {
      return (
        <>
          <button type="button" className="btn btn-sm" disabled={busy} onClick={() => void act(() => tidy.removeModel(m.id))}>
            Remove
          </button>
          <button type="button" className="btn btn-sm" onClick={() => setConfirm(null)}>
            Keep it
          </button>
        </>
      );
    }
    if (active) {
      return (
        <button type="button" className="btn btn-sm" onClick={() => void act(() => tidy.pauseModelDownload(true))}>
          <Icon name="pause" />
          Pause
        </button>
      );
    }
    // The copy in use belongs to another app, so there is nothing to download or remove.
    if (m.inUse && !m.path) return null;
    const remove = (
      <button type="button" className="btn btn-sm" disabled={busy} aria-label={`Remove ${m.name}`} onClick={() => setConfirm(m.id)}>
        Remove
      </button>
    );
    if (m.path) {
      return (
        <>
          {!m.inUse && (
            <button type="button" className="btn btn-primary btn-sm" disabled={busy} aria-label={`Use ${m.name}`} onClick={() => void act(() => tidy.useModel(m.path!))}>
              Use
            </button>
          )}
          {remove}
        </>
      );
    }
    return (
      <>
        <button
          type="button"
          className={`btn btn-sm${m.recommended ? " btn-primary" : ""}`}
          disabled={busy || downloading}
          aria-label={`${m.partialBytes > 0 ? "Resume" : "Download"} ${m.name}`}
          onClick={() => void act(() => tidy.startModelDownload(m.id))}
        >
          {m.partialBytes > 0 ? "Resume" : "Download"}
        </button>
        {m.partialBytes > 0 && remove}
      </>
    );
  }
}
