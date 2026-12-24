import { useEffect, useRef, useState, type FormEvent } from "react";
import { pictures, thumbnail, type PictureDetails, type PictureFile } from "../lib/pictures";
import { showFiles, showLabel } from "../lib/reveal";
import { errorText, formatBytes } from "../lib/service";
import { Icon } from "./Icon";

interface Props {
  picture: PictureFile;
  /** The AI model for pictures is downloaded. */
  canAsk: boolean;
  onClose: () => void;
  /** Undefined at the first or last picture. */
  onPrevious?: () => void;
  onNext?: () => void;
}

/** One picture up close, with its details and a box to ask the AI model about it. */
export function PictureViewer({ picture, canAsk, onClose, onPrevious, onNext }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [src, setSrc] = useState<string | null>(null);
  const [details, setDetails] = useState<PictureDetails | null>(null);
  const [question, setQuestion] = useState("");
  const [answer, setAnswer] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const current = useRef(picture.path);
  current.current = picture.path;

  useEffect(() => dialog.current?.showModal(), []);

  useEffect(() => {
    let live = true;
    setSrc(null);
    setDetails(null);
    setAnswer(null);
    setBusy(false);
    setError(null);
    thumbnail(picture.path, 1280)
      .then((s) => live && setSrc(s))
      .catch((err) => live && setError(errorText(err)));
    pictures
      .details(picture.path)
      .then((d) => live && setDetails(d))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [picture.path]);

  async function ask(q: string | null) {
    const path = picture.path;
    setBusy(true);
    setError(null);
    setAnswer(null);
    setCopied(false);
    try {
      const a = await pictures.askOne(path, q);
      if (current.current === path) setAnswer(a);
    } catch (err) {
      if (current.current === path) setError(errorText(err));
    } finally {
      if (current.current === path) setBusy(false);
    }
  }

  function submit(e: FormEvent) {
    e.preventDefault();
    if (question.trim() && !busy) void ask(question.trim());
  }

  const facts = details && [
    `${details.width} × ${details.height}`,
    formatBytes(picture.sizeBytes),
    details.taken && `taken ${details.taken.slice(0, 10)}`,
    details.camera,
  ];
  return (
    <dialog
      ref={dialog}
      className="viewer"
      aria-label={picture.name}
      onClose={onClose}
      onKeyDown={(e) => {
        if ((e.target as HTMLElement).tagName === "INPUT") return;
        if (e.key === "ArrowLeft") onPrevious?.();
        if (e.key === "ArrowRight") onNext?.();
      }}
    >
      <header className="row">
        <strong className="spacer truncate" title={picture.path}>
          {picture.name}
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
      <div className="viewer-picture">{src ? <img src={src} alt={details?.look?.description ?? picture.name} /> : <span className="muted">Opening…</span>}</div>
      <div className="stack" style={{ gap: 10 }}>
        {facts && <p className="small">{facts.filter(Boolean).join(" · ")}</p>}
        {details?.hasLocation && (
          <p className="small row" style={{ gap: 6 }}>
            <Icon name="info" size={15} className="warn-icon" />
            This file says where the picture was taken. “Remove private details” makes a copy without it.
          </p>
        )}
        {details?.look && <p>{details.look.description}</p>}
        {canAsk && (
          <form className="row" onSubmit={submit}>
            <input
              className="text-input spacer"
              value={question}
              onChange={(e) => setQuestion(e.currentTarget.value)}
              placeholder="Ask about this picture"
              aria-label="Ask about this picture"
              maxLength={300}
              autoComplete="off"
            />
            <button type="submit" className="btn btn-sm btn-primary" disabled={busy || !question.trim()}>
              Ask
            </button>
            <button type="button" className="btn btn-sm" disabled={busy} onClick={() => void ask(null)}>
              Read the text
            </button>
          </form>
        )}
        {busy && (
          <p className="small" role="status">
            Looking at the picture. The first question takes longer.
          </p>
        )}
        {answer && (
          <div className="viewer-answer" role="status">
            <p>{answer}</p>
            <button
              type="button"
              className="link-btn"
              onClick={() => navigator.clipboard.writeText(answer).then(() => setCopied(true), () => {})}
            >
              {copied ? "Copied" : "Copy"}
            </button>
          </div>
        )}
        {error && (
          <p className="error-text" role="alert">
            {error}
          </p>
        )}
        <button type="button" className="link-btn" style={{ alignSelf: "flex-start" }} onClick={() => showFiles([picture.path]).catch((err) => setError(errorText(err)))}>
          {showLabel}
        </button>
      </div>
    </dialog>
  );
}
