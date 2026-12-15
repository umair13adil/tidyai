import { useEffect, useState } from "react";
import { Icon, Logo } from "../components/Icon";
import { formatBytes, tidy } from "../lib/service";
import type { Hardware, ModelInfo } from "../lib/types";

/** First launch. The only question here is consent to download the model. */
export function Welcome({ onStart }: { onStart: () => void }) {
  const [hw, setHw] = useState<Hardware | null>(null);
  const [model, setModel] = useState<ModelInfo | null>(null);

  useEffect(() => {
    tidy.getHardware().then(setHw);
    tidy.getModel().then(setModel);
  }, []);

  function start() {
    tidy.startModelDownload();
    onStart();
  }

  return (
    <main className="welcome">
      <Logo size={88} />
      <div>
        <h1>Tidy sorts, renames and cleans up your files.</h1>
        <p className="lede">It runs on this computer and never uploads anything.</p>
      </div>
      <section className="card setup-card" aria-label="Setup">
        <div className="setup-line">
          <Icon name="chip" size={20} />
          <span>
            <strong>Set up for {hw?.machine ?? "this computer"}:</strong>{" "}
            <span className="muted">
              {hw ? `${hw.memoryGb} GB memory${hw.gpu ? `, ${hw.gpu}` : ""}.` : "checking…"}
            </span>
          </span>
        </div>
        <div className="setup-line">
          <Icon name="download" size={20} />
          <span>
            <strong>First, Tidy downloads its AI model:</strong>{" "}
            <span className="muted">
              {model ? formatBytes(model.sizeBytes) : "about 2.5 GB"}, once. You can start using Tidy while it downloads.
            </span>
          </span>
        </div>
        {hw && hw.memoryGb < 8 && (
          <div className="setup-line">
            <Icon name="info" size={20} />
            <span className="muted">
              Your computer has {hw.memoryGb} GB of memory, so Tidy will use a smaller AI model. Simple requests work best.
            </span>
          </div>
        )}
      </section>
      <div className="stack" style={{ alignItems: "center", gap: 14 }}>
        <button type="button" className="btn btn-primary btn-lg" onClick={start} autoFocus>
          Get started
        </button>
        <button type="button" className="link-btn">
          I already have a model file
        </button>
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
