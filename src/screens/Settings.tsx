import { useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { ModelPicker } from "../components/ModelPicker";
import { ModelStatusPanel } from "../components/ModelStatus";
import { chooseFolder, chooseModelFile, errorText, formatBytes, PRIVACY_URL, reportUrl, tidy, useModelStatus } from "../lib/service";
import type { FoundModel, ModelInfo, Settings as SettingsData } from "../lib/types";

export function Settings({ onFoldersChanged }: { onFoldersChanged: () => void }) {
  const [data, setData] = useState<SettingsData | null>(null);
  const [model, setModel] = useState<ModelInfo | null>(null);
  const [found, setFound] = useState<FoundModel[] | null>(null);
  const [picking, setPicking] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const status = useModelStatus();

  useEffect(() => {
    tidy.settings().then(setData).catch((err) => setError(errorText(err)));
  }, []);
  useEffect(() => {
    tidy.getModel().then(setModel).catch(() => {});
  }, [status.state]);

  async function act(action: () => Promise<void>) {
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
    }
  }

  const changeFolders = (next: SettingsData) => {
    setData(next);
    onFoldersChanged();
  };

  const addFolder = () =>
    act(async () => {
      const path = await chooseFolder();
      if (!path) return;
      await tidy.addFolder(path);
      changeFolders(await tidy.settings());
    });

  const openPicker = () =>
    act(async () => {
      setPicking(true);
      setFound(null);
      const list = await tidy.detectModels();
      setFound(list);
      setSelected(list.find((m) => m.path !== model?.path)?.path ?? list[0]?.path ?? null);
    });

  const useModel = (path: string) =>
    act(async () => {
      await tidy.useModel(path);
      setPicking(false);
    });

  const importFile = () =>
    act(async () => {
      const path = await chooseModelFile();
      if (path) await useModel(path);
    });

  if (!data) {
    return (
      <main className="main" aria-busy={!error}>
        {error && (
          <p className="error-text" role="alert">
            {error}
          </p>
        )}
      </main>
    );
  }

  return (
    <main className="main" style={{ gap: 20 }}>
      <h1 className="h1">Settings</h1>
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      <div className="grid-2">
        <div className="stack" style={{ gap: 16 }}>
          <section className="card section" aria-labelledby="folders-title">
            <div>
              <h2 id="folders-title" className="h2">
                Folders TidyAI can use
              </h2>
              <p className="small">TidyAI never touches files outside this list.</p>
            </div>
            {data.folders.map((f) => (
              <div key={f.path} className="srow">
                <Icon name={f.blocked ? "alert" : "folder"} className={f.blocked ? "warn-icon" : "teal-icon"} />
                <div className="spacer">
                  <div className="label">{f.name}</div>
                  <div className={`sub${f.blocked ? " warn" : ""}`}>{f.blocked ? "TidyAI can’t open this folder. Check it still exists and that TidyAI is allowed to use it." : f.path}</div>
                </div>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => act(async () => changeFolders(await tidy.removeFolder(f.path)))}
                  aria-label={`Remove ${f.name}`}
                >
                  Remove
                </button>
              </div>
            ))}
            <div>
              <button type="button" className="btn btn-sm" onClick={addFolder}>
                <Icon name="plus" />
                Add folder
              </button>
            </div>
          </section>

          <section className="card section" aria-labelledby="privacy-title">
            <div>
              <h2 id="privacy-title" className="h2">
                Privacy
              </h2>
              <p className="small">TidyAI works offline. It only goes online to download the AI model. Your files, requests and history stay on this computer.</p>
            </div>
            <p className="small">
              Typed requests are read by an AI model that runs on this computer. It can be wrong, so TidyAI always shows a preview first.
            </p>
            <div className="row" style={{ gap: 20, flexWrap: "wrap" }}>
              <a href={PRIVACY_URL} target="_blank" rel="noreferrer">
                Privacy policy
              </a>
              <a href={reportUrl("")} target="_blank" rel="noreferrer">
                Report a problem with an AI result
              </a>
            </div>
          </section>
        </div>

        <div className="stack" style={{ gap: 16 }}>
          <section className="card section" aria-labelledby="model-title">
            <div>
              <h2 id="model-title" className="h2">
                AI model
              </h2>
              <p className="small">Picked for this computer. Change it if you want something faster or smarter.</p>
            </div>
            <ModelStatusPanel />
            {model && (
              <dl style={{ margin: 0 }}>
                <div className="kv">
                  <dt>Model</dt>
                  <dd>
                    {model.name} · {model.quant}
                  </dd>
                </div>
                <div className="kv">
                  <dt>Size</dt>
                  <dd>{formatBytes(model.sizeBytes)}</dd>
                </div>
                <div className="kv">
                  <dt>Runs on</dt>
                  <dd>{model.backend}</dd>
                </div>
                <div className="kv">
                  <dt>Context</dt>
                  <dd>{Math.round(model.contextTokens / 1024)}k tokens</dd>
                </div>
              </dl>
            )}
            {model?.path && (
              <p className="small" style={{ overflowWrap: "anywhere" }}>
                File: {model.path}
              </p>
            )}
            {picking && (
              <div className="stack" style={{ gap: 10 }}>
                {found === null && <p className="small">Looking for models on this computer…</p>}
                {found?.length === 0 && (
                  <p className="small">No other models found in the llama.cpp, Hugging Face, LM Studio or Ollama folders.</p>
                )}
                {found && found.length > 0 && <ModelPicker models={found} selected={selected} onSelect={setSelected} inUse={model?.path} />}
                <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
                  {found && found.length > 0 && (
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={!selected || selected === model?.path}
                      onClick={() => selected && useModel(selected)}
                    >
                      Use this model
                    </button>
                  )}
                  <button type="button" className="btn btn-sm" onClick={() => act(async () => {
                    await tidy.startModelDownload();
                    setPicking(false);
                  })}>
                    Download the recommended model
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => setPicking(false)}>
                    Cancel
                  </button>
                </div>
              </div>
            )}
            {!picking && (
              <div className="row" style={{ gap: 8 }}>
                <button type="button" className="btn btn-sm" onClick={openPicker}>
                  Change model
                </button>
                <button type="button" className="btn btn-sm" onClick={importFile}>
                  Import a .gguf file
                </button>
              </div>
            )}
          </section>

          <section className="card section" aria-labelledby="history-title">
            <div>
              <h2 id="history-title" className="h2">
                History
              </h2>
              <p className="small">Kept on this computer so you can undo. Older runs are removed and can’t be undone.</p>
            </div>
            <dl style={{ margin: 0 }}>
              <div className="kv">
                <dt id="keep-label">Keep history for</dt>
                <dd>
                  <select
                    className="select"
                    aria-labelledby="keep-label"
                    value={data.historyDays}
                    onChange={(e) => {
                      const days = Number(e.currentTarget.value);
                      void act(async () => setData(await tidy.setHistoryDays(days)));
                    }}
                  >
                    <option value={30}>30 days</option>
                    <option value={90}>90 days</option>
                    <option value={365}>1 year</option>
                    <option value={0}>Always</option>
                  </select>
                </dd>
              </div>
              <div className="kv">
                <dt>Space used</dt>
                <dd>{formatBytes(data.historyBytes)}</dd>
              </div>
            </dl>
            {confirmClear ? (
              <div className="stack" style={{ gap: 8 }}>
                <p className="small">This removes every run from History. Those runs can’t be undone after this.</p>
                <div className="row" style={{ gap: 8 }}>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() =>
                      act(async () => {
                        setData(await tidy.clearHistory());
                        setConfirmClear(false);
                      })
                    }
                  >
                    Clear history
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => setConfirmClear(false)}>
                    Keep it
                  </button>
                </div>
              </div>
            ) : (
              <div>
                <button type="button" className="btn btn-sm" onClick={() => setConfirmClear(true)}>
                  Clear history
                </button>
              </div>
            )}
          </section>

          <p className="small">
            TidyAI {data.version} · Apache 2.0 ·{" "}
            <a href="https://github.com/umair13adil/tidyai" target="_blank" rel="noreferrer">
              Source on GitHub
            </a>{" "}
            ·{" "}
            <button type="button" className="link-btn" style={{ fontSize: 13 }} onClick={() => act(() => tidy.openNotices())}>
              Third-party licenses
            </button>
          </p>
        </div>
      </div>
    </main>
  );
}
