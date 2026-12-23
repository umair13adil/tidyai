import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { tidy } from "../lib/service";
import { ProgressBar } from "./ui";

interface Progress {
  title: string;
  detail: string;
  /** Null when the total isn't known. */
  percent: number | null;
}

/** Shows what TidyAI is reading before it can show a plan, with a way to stop. */
export function WorkProgress() {
  const [progress, setProgress] = useState<Progress | null>(null);
  const [stopping, setStopping] = useState(false);

  useEffect(() => {
    const stop = listen<Progress>("work-progress", (e) => setProgress(e.payload));
    return () => void stop.then((f) => f());
  }, []);

  if (!progress) return null;
  return (
    <div className="card stack" style={{ gap: 10 }} role="status">
      <div className="row" style={{ gap: 12 }}>
        <div className="spacer" style={{ minWidth: 0 }}>
          <strong>{progress.title}</strong>
          <div className="small truncate">{progress.detail}</div>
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
        <ProgressBar value={progress.percent} label={progress.title} />
      </div>
      <span className="small">This happens on this computer. Nothing changes until you approve the plan.</span>
    </div>
  );
}
