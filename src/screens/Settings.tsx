import { useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { ModelStatusPanel } from "../components/ModelStatus";
import { formatBytes, tidy, useModelStatus } from "../lib/service";
import type { ModelInfo, Settings as SettingsData } from "../lib/types";

export function Settings() {
  const [data, setData] = useState<SettingsData | null>(null);
  const [model, setModel] = useState<ModelInfo | null>(null);
  const status = useModelStatus();

  useEffect(() => {
    tidy.settings().then(setData);
  }, []);
  useEffect(() => {
    tidy.getModel().then(setModel);
  }, [status.state]);

  if (!data) return <main className="main" aria-busy="true" />;

  return (
    <main className="main" style={{ gap: 20 }}>
      <h1 className="h1">Settings</h1>
      <div className="grid-2">
        <div className="stack" style={{ gap: 16 }}>
          <section className="card section" aria-labelledby="folders-title">
            <div>
              <h2 id="folders-title" className="h2">
                Folders Tidy can use
              </h2>
              <p className="small">Tidy never touches files outside this list.</p>
            </div>
            {data.folders.map((f) => (
              <div key={f.path} className="srow">
                <Icon name={f.blocked ? "alert" : "folder"} className={f.blocked ? "warn-icon" : "teal-icon"} />
                <div className="spacer">
                  <div className="label">{f.name}</div>
                  <div className={`sub${f.blocked ? " warn" : ""}`}>{f.blocked ? "macOS hasn’t allowed access yet" : f.path}</div>
                </div>
                {f.blocked ? (
                  <button type="button" className="btn btn-sm">
                    Open System Settings
                  </button>
                ) : (
                  <button type="button" className="btn btn-sm" onClick={async () => setData(await tidy.removeFolder(f.path))} aria-label={`Remove ${f.name}`}>
                    Remove
                  </button>
                )}
              </div>
            ))}
            <div>
              <button type="button" className="btn btn-sm">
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
              <p className="small">Tidy works offline. It only goes online to download the AI model.</p>
            </div>
            <div className="srow">
              <div className="spacer">
                <div className="label" id="crash-label">
                  Send crash reports
                </div>
                <div className="sub">{data.crashReports ? "On" : "Off"}. No file names or contents are ever included.</div>
              </div>
              <button
                type="button"
                role="switch"
                className="switch"
                aria-checked={data.crashReports}
                aria-labelledby="crash-label"
                onClick={async () => setData(await tidy.setCrashReports(!data.crashReports))}
              >
                <span />
              </button>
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
            <div className="row" style={{ gap: 8 }}>
              <button type="button" className="btn btn-sm">
                Change model
              </button>
              <button type="button" className="btn btn-sm">
                Import a .gguf file
              </button>
            </div>
          </section>

          <section className="card section" aria-labelledby="history-title">
            <div>
              <h2 id="history-title" className="h2">
                History
              </h2>
              <p className="small">Kept on this computer so you can undo.</p>
            </div>
            <dl style={{ margin: 0 }}>
              <div className="kv">
                <dt>Keep history for</dt>
                <dd>{data.historyDays} days</dd>
              </div>
              <div className="kv">
                <dt>Space used</dt>
                <dd>{formatBytes(data.historyBytes)}</dd>
              </div>
            </dl>
            <div>
              <button type="button" className="btn btn-sm" onClick={async () => setData(await tidy.clearHistory())}>
                Clear history
              </button>
            </div>
          </section>

          <p className="small">
            Tidy {data.version} · Apache 2.0 ·{" "}
            <a href="https://github.com/umair13adil/tidyai" target="_blank" rel="noreferrer">
              Source on GitHub
            </a>
          </p>
        </div>
      </div>
    </main>
  );
}
