import { useEffect, useRef, useState } from "react";
import { isVideo } from "../lib/media";
import { thumbnail } from "../lib/pictures";
import { Icon } from "./Icon";

/** A small picture that loads once it is close to the visible part of the page. */
export function Thumb({ path, max = 320, alt = "" }: { path: string; max?: number; alt?: string }) {
  const box = useRef<HTMLSpanElement>(null);
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let near = false;
    let live = true;
    setSrc(null);
    setFailed(false);
    const watch = new IntersectionObserver(
      ([entry]) => {
        near = entry.isIntersecting;
        if (!near) return;
        thumbnail(path, max, () => live && near)
          .then((url) => {
            if (!live || !url) return;
            setSrc(url);
            watch.disconnect();
          })
          .catch(() => live && setFailed(true));
      },
      { rootMargin: "300px" },
    );
    watch.observe(box.current!);
    return () => {
      live = false;
      watch.disconnect();
    };
  }, [path, max]);

  return (
    <span className="thumb" ref={box} title={failed ? `TidyAI can’t open this ${isVideo(path) ? "video" : "picture"}` : undefined}>
      {src ? <img src={src} alt={alt} draggable={false} /> : <Icon name={isVideo(path) ? "play" : failed ? "alert" : "image"} size={20} />}
    </span>
  );
}
