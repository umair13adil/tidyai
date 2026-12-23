import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { tidy } from "../lib/service";
import { ProgressBar } from "./ui";

interface Progress {
  done: number;
  total: number;
  name: string;
}

/** Shows which document is being read, with a way to stop. */
export function ReadingProgress() {
  const [progress, setProgress] = useState<Progress | null>(null);
  const [stopping, setStopping] = useState(false);

  useEffect(() => {
    const stop = listen<Progress>("reading-progress", (e) => setProgress(e.payload));
    return () => void stop.then((f) => f());
  }, []);

  if (!progress) return null;
  return (
    <div className="card stack" style={{ gap: 10 }} role="status">
      <div className="row" style={{ gap: 12 }}>
        <div className="spacer" style={{ minWidth: 0 }}>
          <strong>
            Reading document {progress.done + 1} of {progress.total}
          </strong>
          <div className="small truncate">{progress.name}</div>
        </div>
        <button
          type="button"
          className="btn btn-sm"
          disabled={stopping}
          onClick={() => {
            setStopping(true);
            tidy.stopRun().catch(() => setStopping(false));
          }}
        >
          {stopping ? "Stopping…" : "Stop here"}
        </button>
      </div>
      <div className="row">
        <ProgressBar value={Math.floor((progress.done / progress.total) * 100)} label="Reading documents" />
      </div>
      <span className="small">Documents are read on this computer. Nothing changes until you approve the new names.</span>
    </div>
  );
}
