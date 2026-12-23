import { useEffect, useState } from "react";
import { Icon, Logo } from "../components/Icon";
import { ModelPicker } from "../components/ModelPicker";
import { chooseModelFile, errorText, formatBytes, tidy } from "../lib/service";
import type { FoundModel, Hardware, ModelInfo } from "../lib/types";

/**
 * First launch. TidyAI first looks for a model that is already on this computer
 * (llama.cpp, Hugging Face, LM Studio or Ollama). If it finds one, the user can
 * use it or download the recommended one instead. Otherwise the only question
 * is consent to download.
 */
export function Welcome({ onStart }: { onStart: () => void }) {
  const [hw, setHw] = useState<Hardware | null>(null);
  const [model, setModel] = useState<ModelInfo | null>(null);
  const [found, setFound] = useState<FoundModel[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    tidy.getHardware().then(setHw).catch(() => {});
    tidy.getModel().then(setModel).catch(() => {});
    tidy
      .detectModels()
      .then((list) => {
        setFound(list);
        setSelected(list[0]?.path ?? null);
      })
      .catch(() => setFound([]));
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

  const download = () => run(() => tidy.startModelDownload());
  const useSelected = () => run(() => tidy.useModel(selected!));
  async function pickFile() {
    const path = await chooseModelFile();
    if (path) await run(() => tidy.useModel(path));
  }

  const haveModels = found !== null && found.length > 0;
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
            <span className="muted">{hw ? `${hw.memoryGb} GB memory${hw.gpu ? `, ${hw.gpu}` : ""}.` : "checking…"}</span>
          </span>
        </div>
        {found === null && (
          <div className="setup-line">
            <Icon name="search" size={20} />
            <span className="muted">Checking for AI models already on this computer…</span>
          </div>
        )}
        {found !== null && !haveModels && (
          <div className="setup-line">
            <Icon name="download" size={20} />
            <span>
              <strong>First, TidyAI downloads its AI model:</strong>{" "}
              <span className="muted">{downloadSize}, once. You can start using TidyAI while it downloads.</span>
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
                <span className="muted">TidyAI can use {found.length === 1 ? "it" : "one of them"}, so there is nothing to download.</span>
              </span>
            </div>
            <ModelPicker models={found} selected={selected} onSelect={setSelected} />
          </>
        )}
        {hw && hw.memoryGb < 8 && (
          <div className="setup-line">
            <Icon name="info" size={20} />
            <span className="muted">
              Your computer has {hw.memoryGb} GB of memory, so TidyAI recommends a smaller AI model. Simple requests work best.
            </span>
          </div>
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
              Use this model
            </button>
            <button type="button" className="link-btn" onClick={download} disabled={busy}>
              Download {model?.name ?? "the recommended model"} instead ({downloadSize})
            </button>
          </>
        ) : (
          <button type="button" className="btn btn-primary btn-lg" onClick={download} disabled={busy || found === null} autoFocus>
            Get started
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
