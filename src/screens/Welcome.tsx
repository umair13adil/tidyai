import { useEffect, useState } from "react";
import { Icon, Logo } from "../components/Icon";
import { ModelPicker } from "../components/ModelPicker";
import { chooseModelFile, describeHardware, errorText, formatBytes, tidy } from "../lib/service";
import type { FoundModel, ModelLibrary } from "../lib/types";

/**
 * First launch. TidyAI first looks for a model that is already on this computer,
 * in the folders of other AI apps and then on the drives. The best one is
 * selected, and the recommended download is offered as another option if it would
 * suit this computer better. Otherwise the only question is consent to download.
 */

/** Stands for "download the recommended model" in the list of found models. */
const DOWNLOAD = "download";

export function Welcome({ onStart }: { onStart: () => void }) {
  const [library, setLibrary] = useState<ModelLibrary | null>(null);
  const [choice, setChoice] = useState<string | null>(null);
  const [found, setFound] = useState<FoundModel[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [searching, setSearching] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    tidy.modelLibrary().then(setLibrary).catch(() => {});
    const show = (list: FoundModel[]) => {
      setFound(list);
      setSelected(list[0]?.path ?? null);
      return list.length > 0;
    };
    tidy
      .detectModels()
      .then(async (list) => show(list) || show(await tidy.detectModels(true)))
      .catch(() => setFound((list) => list ?? []))
      .finally(() => setSearching(false));
  }, []);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
      onStart();
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  const download = () => run(() => tidy.startModelDownload(model?.id));
  const useSelected = () =>
    run(async () => {
      if (selected !== DOWNLOAD) return tidy.useModel(selected!);
      // Use what is here until the better model has arrived.
      await tidy.useModel(found![0].path);
      await tidy.startModelDownload(recommended!.id, true);
    });
  async function pickFile() {
    const path = await chooseModelFile();
    if (path) await run(() => tidy.useModel(path));
  }

  const hw = library?.hardware;
  const recommended = library?.models.find((m) => m.recommended);
  const model = library?.models.find((m) => m.id === choice) ?? recommended;
  const haveModels = found !== null && found.length > 0;
  // Offered next to the models that are here, unless it is one of them.
  const better = found?.some((m) => m.recommended) ? undefined : recommended;
  const downloadSize = model ? formatBytes(model.sizeBytes) : "about 2.5 GB";

  return (
    <main className="welcome">
      <Logo size={88} />
      <div>
        <h1>TidyAI sorts, renames and cleans up your files.</h1>
        <p className="lede">It runs on this computer and never uploads anything.</p>
      </div>
      <section className="card setup-card" aria-label="Setup">
        <div className="setup-line">
          <Icon name="chip" size={20} />
          <span>
            <strong>Set up for {hw?.machine ?? "this computer"}:</strong>{" "}
            <span className="muted">{hw ? `${describeHardware(hw)}.` : "checking what it can run…"}</span>
          </span>
        </div>
        {searching && !haveModels && (
          <div className="setup-line" role="status">
            <Icon name="search" size={20} />
            <span className="muted">{found === null ? "Checking for AI models already on this computer…" : "Looking on your drives for an AI model you already have…"}</span>
          </div>
        )}
        {found !== null && !haveModels && (
          <div className="setup-line">
            <Icon name="download" size={20} />
            <span>
              <strong>
                {model && model !== recommended ? "Your choice" : "Recommended AI model"}: {model?.name ?? "…"}, {downloadSize}.
              </strong>{" "}
              <span className="muted">
                {model === recommended ? library?.recommendation.reason : (model?.warning ?? model?.summary)} You can use TidyAI while it downloads.
              </span>
            </span>
          </div>
        )}
        {haveModels && (
          <>
            <div className="setup-line">
              <Icon name="check" size={20} />
              <span>
                <strong>
                  Found {found.length === 1 ? "an AI model" : `${found.length} AI models`} on this computer.
                </strong>{" "}
                <span className="muted">
                  {found.length === 1 ? "It is selected" : "The best fit is selected"}, so there is nothing to download.
                </span>
              </span>
            </div>
            <ModelPicker models={found} selected={selected} onSelect={setSelected}>
              {better && (
                <label className="model-option" data-checked={selected === DOWNLOAD || undefined}>
                  <input type="radio" name="found-model" checked={selected === DOWNLOAD} onChange={() => setSelected(DOWNLOAD)} />
                  <span className="stack" style={{ gap: 2, minWidth: 0 }}>
                    <span className="row" style={{ gap: 8, flexWrap: "wrap" }}>
                      <strong>
                        Download {better.name} · {formatBytes(better.sizeBytes)}
                      </strong>
                      <span className="pill neutral">Recommended</span>
                    </span>
                    <span className="small">{library?.recommendation.reason} TidyAI uses the model you have until it is ready.</span>
                  </span>
                </label>
              )}
            </ModelPicker>
          </>
        )}
        {library && !haveModels && found !== null && (
          <details>
            <summary className="small">Choose a different model</summary>
            <div className="model-list" role="radiogroup" aria-label="AI models" style={{ marginTop: 10 }}>
              {library.models.map((m) => (
                <label key={m.id} className="model-option" data-checked={model?.id === m.id || undefined}>
                  <input type="radio" name="download-model" checked={model?.id === m.id} onChange={() => setChoice(m.id)} />
                  <span className="stack" style={{ gap: 2, minWidth: 0 }}>
                    <span className="row" style={{ gap: 8 }}>
                      <strong>
                        {m.name} · {formatBytes(m.sizeBytes)}
                      </strong>
                      {m.recommended && <span className="pill neutral">Recommended</span>}
                    </span>
                    <span className="small">{m.warning ?? m.summary}</span>
                  </span>
                </label>
              ))}
            </div>
          </details>
        )}
      </section>
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      <div className="stack" style={{ alignItems: "center", gap: 14 }}>
        {haveModels ? (
          <>
            <button type="button" className="btn btn-primary btn-lg" onClick={useSelected} disabled={busy || !selected} autoFocus>
              {selected === DOWNLOAD ? "Download and start" : "Use this model"}
            </button>
          </>
        ) : (
          <button type="button" className="btn btn-primary btn-lg" onClick={download} disabled={busy || found === null || !library} autoFocus>
            Download and start
          </button>
        )}
        <button type="button" className="link-btn" onClick={pickFile} disabled={busy}>
          {haveModels ? "Choose a different .gguf file" : "I already have a model file"}
        </button>
        <button type="button" className="link-btn" onClick={onStart} disabled={busy}>
          Skip for now
        </button>
        <p className="small">Without the AI model, suggestions still work. Typed requests need it.</p>
      </div>
      <div className="promises small">
        <span>
          <Icon name="shield" size={16} />
          No account
        </span>
        <span>
          <Icon name="eye" size={16} />
          No telemetry
        </span>
        <span>
          <Icon name="check" size={16} />
          Works offline after setup
        </span>
      </div>
    </main>
  );
}
