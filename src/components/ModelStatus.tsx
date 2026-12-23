import { useEffect, useState, type ReactNode } from "react";
import { chooseModelFile, describeDownload, downloadPercent, formatBytes, tidy, useModelStatus } from "../lib/service";
import type { ModelInfo, ModelStatus } from "../lib/types";
import { Icon, type IconName } from "./Icon";
import { ProgressBar } from "./ui";

function useModelInfo(status: ModelStatus) {
  const [info, setInfo] = useState<ModelInfo | null>(null);
  // Re-read when the state changes, since "Use the smaller model" switches tiers.
  useEffect(() => {
    tidy.getModel().then(setInfo).catch(() => {});
  }, [status.state]);
  return info;
}

/** Compact status at the bottom of the sidebar. */
export function SidebarModelCard() {
  const status = useModelStatus();
  const info = useModelInfo(status);
  switch (status.state) {
    case "ready":
    case "asleep":
      return (
        <div className="model-card ready">
          <span className={`dot${status.state === "asleep" ? " asleep" : ""}`} />
          <div>
            <div style={{ fontWeight: 600 }}>{status.state === "ready" ? "AI model ready" : "AI model on standby"}</div>
            <div className="muted" style={{ fontSize: 12 }}>
              {info?.name.replace(" Instruct", "")}
            </div>
          </div>
        </div>
      );
    case "downloading": {
      const pct = downloadPercent(status);
      return (
        <div className="model-card">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <strong>AI model</strong>
            <span className="muted">{status.paused ? "Paused" : `${pct}%`}</span>
          </div>
          <div className="row">
            <ProgressBar value={pct} label="AI model download" />
          </div>
          <div className="muted" style={{ fontSize: 12 }}>
            Suggestions work now
          </div>
        </div>
      );
    }
    case "warming_up":
      return (
        <div className="model-card">
          <strong>Getting the AI model ready</strong>
          <div className="row">
            <ProgressBar value={null} label="AI model warm-up" />
          </div>
        </div>
      );
    case "failed":
    case "low_disk":
      return (
        <div className="model-card problem">
          <strong>{status.state === "failed" ? "The AI model has a problem" : "Not enough disk space"}</strong>
          <div className="muted" style={{ fontSize: 12 }}>
            See Settings. Suggestions still work.
          </div>
        </div>
      );
    default:
      return null;
  }
}

interface PanelContent {
  tag: string;
  tagClass: string;
  icon: IconName;
  title: string;
  text: string;
}

async function pickFile() {
  const path = await chooseModelFile();
  if (path) await tidy.useModel(path).catch(() => {});
}

/** Full status card with its actions, shown in Settings › AI model. */
export function ModelStatusPanel() {
  const status = useModelStatus();
  const info = useModelInfo(status);
  let c: PanelContent;
  let extra: ReactNode = null;
  let actions: ReactNode = null;

  switch (status.state) {
    case "not_started":
      c = { tag: "Not downloaded", tagClass: "neutral", icon: "download", title: "AI model not downloaded", text: "TidyAI needs it for typed requests. The suggestions work without it." };
      actions = (
        <button type="button" className="btn btn-primary btn-sm" onClick={() => void tidy.startModelDownload()}>
          Download {info ? formatBytes(info.sizeBytes) : ""}
        </button>
      );
      break;
    case "downloading": {
      const pct = downloadPercent(status);
      c = {
        tag: status.paused ? "Paused" : "Downloading",
        tagClass: "",
        icon: "download",
        title: "Downloading the AI model",
        text: `${describeDownload(status)}. Continues on its own if the connection drops.`,
      };
      extra = (
        <div className="row">
          <ProgressBar value={pct} label="AI model download" />
        </div>
      );
      actions = (
        <button type="button" className="btn btn-sm" onClick={() => void tidy.pauseModelDownload(!status.paused)}>
          <Icon name={status.paused ? "play" : "pause"} />
          {status.paused ? "Resume" : "Pause"}
        </button>
      );
      break;
    }
    case "warming_up":
      c = { tag: "Warming up", tagClass: "", icon: "sparkle", title: "Getting the AI model ready", text: "Loading it into memory. Large models take longer." };
      extra = (
        <div className="row">
          <ProgressBar value={null} label="AI model warm-up" />
        </div>
      );
      break;
    case "asleep":
      c = { tag: "Standby", tagClass: "", icon: "check", title: "AI model on standby", text: `${info?.name ?? "The model"} loads when you ask for something, and frees its memory after 5 minutes without use.` };
      break;
    case "ready":
      c =
        info?.tier === "basic"
          ? { tag: "Basic mode", tagClass: "slate", icon: "info", title: "Using a smaller AI model", text: `${info.name.replace(" Instruct", "")} is running on the ${info.backend ?? "processor"}. Simple requests work best.` }
          : { tag: "Ready", tagClass: "", icon: "check", title: "AI model ready", text: `${info?.name ?? "The model"} · running on the ${info?.backend ?? "processor"}.` };
      break;
    case "failed":
      c = { tag: "Failed", tagClass: "danger", icon: "alert", title: "The AI model isn’t working", text: `${status.message} The suggestions still work.` };
      actions = (
        <>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={() => void (info?.path ? tidy.useModel(info.path) : tidy.startModelDownload())}
          >
            Try again
          </button>
          <button type="button" className="btn btn-sm" onClick={() => void pickFile()}>
            Pick a model file
          </button>
        </>
      );
      break;
    case "low_disk": {
      const short = status.neededBytes - status.freeBytes;
      c = {
        tag: "Low disk space",
        tagClass: "warn",
        icon: "disk",
        title: "Not enough disk space",
        text: `TidyAI needs ${formatBytes(status.neededBytes)} free and this drive has ${formatBytes(status.freeBytes)}. Free up ${formatBytes(short)}${status.smallerModel ? `, or use the smaller model (${formatBytes(status.smallerModelBytes)})` : ""}.`,
      };
      actions = (
        <>
          <button type="button" className="btn btn-sm" onClick={() => void tidy.startModelDownload()}>
            Check again
          </button>
          {status.smallerModel && (
            <button type="button" className="btn btn-sm" onClick={() => void tidy.startModelDownload(status.smallerModel!)}>
              Use the smaller model
            </button>
          )}
        </>
      );
      break;
    }
  }

  return (
    <div className={`state-card ${status.state}`} aria-live="polite">
      <div className="row" style={{ justifyContent: "space-between" }}>
        <span className="tile-icon">
          <Icon name={c.icon} size={20} />
        </span>
        <span className={`pill ${c.tagClass}`}>{c.tag}</span>
      </div>
      <h3 className="h2" style={{ margin: 0 }}>
        {c.title}
      </h3>
      <p className="muted" style={{ fontSize: 14 }}>
        {c.text}
      </p>
      {extra}
      {actions && (
        <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
          {actions}
        </div>
      )}
    </div>
  );
}
