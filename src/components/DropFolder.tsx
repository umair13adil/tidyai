import { useEffect, useRef, useState } from "react";
import { tidy } from "../lib/service";
import { Icon } from "./Icon";

/** Lets people drop a folder anywhere on the window to add and open it. */
export function DropFolder({ onDrop }: { onDrop: (path: string) => void }) {
  const [over, setOver] = useState(false);
  const latest = useRef(onDrop);
  latest.current = onDrop;

  useEffect(() => {
    const stop = tidy.onDragDrop((e) => {
      setOver(e.over);
      if (e.paths.length > 0) latest.current(e.paths[0]);
    });
    return () => {
      stop.then((off) => off());
    };
  }, []);

  if (!over) return null;
  return (
    <div className="drop-zone">
      <div>
        <Icon name="folder" size={36} />
        <p className="h2">Drop a folder to open it in TidyAI</p>
        <p className="small">Nothing moves until you approve a plan.</p>
      </div>
    </div>
  );
}
