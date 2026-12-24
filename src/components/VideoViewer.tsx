import { useEffect, useRef, useState } from "react";
import { still } from "../lib/media";
import { showFiles, showLabel } from "../lib/reveal";
import { errorText, formatBytes } from "../lib/service";
import { length, type VideoFile } from "../lib/videos";
import { Icon } from "./Icon";

interface Props {
  video: VideoFile;
  onClose: () => void;
  /** Undefined at the first or last video. */
  onPrevious?: () => void;
  onNext?: () => void;
}

/** One video up close: any moment of it, and what TidyAI knows about it. */
export function VideoViewer({ video: v, onClose, onPrevious, onNext }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [place, setPlace] = useState(0.1);
  const [src, setSrc] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showError, setShowError] = useState<string | null>(null);

  useEffect(() => dialog.current?.showModal(), []);

  useEffect(() => {
    let live = true;
    // Waits for the slider to rest, because each moment has to be decoded.
    const wait = setTimeout(() => {
      still(v.path, place, 1280, v.seconds)
        .then((s) => live && setSrc(s))
        .catch((err) => live && setError(errorText(err)));
    }, 80);
    return () => {
      live = false;
      clearTimeout(wait);
    };
  }, [v, place]);

  const facts = [
    length(v.seconds),
    v.width > 0 && `${v.width} × ${v.height}`,
    formatBytes(v.sizeBytes),
    !v.dateUnsure && !v.film && `recorded ${v.taken.slice(0, 10)}`,
    v.camera,
    v.film?.year,
    v.film?.genres.join(", "),
  ];
  return (
    <dialog ref={dialog} className="viewer" aria-label={v.name} onClose={onClose}>
      <header className="row">
        <strong className="spacer truncate" title={v.path}>
          {v.film?.title ?? v.name}
        </strong>
        <button type="button" className="btn btn-sm" onClick={onPrevious} disabled={!onPrevious}>
          Previous
        </button>
        <button type="button" className="btn btn-sm" onClick={onNext} disabled={!onNext}>
          Next
        </button>
        <button type="button" className="btn btn-sm" onClick={() => dialog.current?.close()}>
          Close
        </button>
      </header>
      <div className="viewer-picture">{src ? <img src={src} alt={v.look?.description ?? v.name} /> : <span className="muted">{error ? "No preview" : "Opening…"}</span>}</div>
      {!error && (
        <input
          type="range"
          className="moment"
          aria-label="Moment in the video"
          min={0}
          max={0.99}
          step={0.01}
          value={place}
          onChange={(e) => setPlace(Number(e.currentTarget.value))}
        />
      )}
      <div className="stack" style={{ gap: 10 }}>
        <p className="small">{facts.filter(Boolean).join(" · ")}</p>
        {v.hasLocation && (
          <p className="small row" style={{ gap: 6 }}>
            <Icon name="info" size={15} className="warn-icon" />
            This file says where the video was recorded. “Remove private details” makes a copy without it.
          </p>
        )}
        {v.look && <p>{v.look.description}</p>}
        {(showError ?? error) && (
          <p className="error-text" role="alert">
            {showError ?? error}
          </p>
        )}
        <button type="button" className="link-btn" style={{ alignSelf: "flex-start" }} onClick={() => showFiles([v.path]).catch((err) => setShowError(errorText(err)))}>
          {showLabel}
        </button>
      </div>
    </dialog>
  );
}
