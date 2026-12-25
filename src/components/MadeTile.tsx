import { useEffect, useState } from "react";
import { album, type Work } from "../lib/album";
import { isVideo, still } from "../lib/media";
import { showFiles, showLabel } from "../lib/reveal";
import { errorText } from "../lib/service";
import { Icon } from "./Icon";
import { Thumb } from "./Thumb";

const nameOf = (path: string) => path.split(/[\\/]/).pop()!;

function typeOf(path: string): string {
  const extension = path.slice(path.lastIndexOf(".") + 1).toLowerCase();
  return isVideo(path) ? `video/${extension}` : `image/${extension === "jpg" ? "jpeg" : extension}`;
}

/** Opens the share window of the system with a file made from a memory. Null if this
 * computer has none for this kind of file. */
export function shareAction(path: string, onError: (text: string | null) => void): (() => void) | null {
  const type = typeOf(path);
  if (!navigator.canShare?.({ files: [new File(["x"], nameOf(path), { type })] })) return null;
  return () => {
    onError(null);
    album
      .read(path)
      .then((bytes) => navigator.share({ files: [new File([bytes as BlobPart], nameOf(path), { type })] }))
      .catch((err: unknown) => {
        // Closing the share window isn't a problem.
        if (err instanceof Error && err.name === "AbortError") return;
        console.warn(err);
        onError("Sharing didn’t work. Show the file in its folder and drag it into a chat instead.");
      });
  };
}

/** A picture or video made from a memory, ready to share again. */
export function MadeTile({ work, title }: { work: Work; title?: string }) {
  const [error, setError] = useState<string | null>(null);
  const share = shareAction(work.path, setError);
  const name = nameOf(work.path);
  const show = () => showFiles([work.path]).catch((err) => setError(errorText(err)));
  return (
    <li className="made">
      <button type="button" className="made-picture" aria-label={`${showLabel}: ${name}`} onClick={show}>
        {isVideo(work.path) ? <VideoStill path={work.path} /> : <Thumb path={work.path} />}
      </button>
      <div className="stack made-text">
        <strong className="truncate" title={name}>
          {title ?? name}
        </strong>
        <span className="small">
          {isVideo(work.path) ? "Video" : "Picture"}, {new Date(work.at * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" })}
        </span>
        {share && (
          <button type="button" className="link-btn" onClick={share}>
            Share…
          </button>
        )}
        <button type="button" className="link-btn" onClick={show}>
          {showLabel}
        </button>
        {error && (
          <p className="error-text small" role="alert">
            {error}
          </p>
        )}
      </div>
    </li>
  );
}

const stills = new Map<string, string>();

function VideoStill({ path }: { path: string }) {
  const [src, setSrc] = useState(stills.get(path) ?? null);
  useEffect(() => {
    if (stills.has(path)) return;
    let live = true;
    // Near the end all photos are in view.
    still(path, 0.93, 320).then(
      (url) => {
        stills.set(path, url);
        if (live) setSrc(url);
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [path]);
  return (
    <span className="thumb">
      {src && <img src={src} alt="" draggable={false} />}
      <span className="made-play">
        <Icon name="play" size={16} />
      </span>
    </span>
  );
}
