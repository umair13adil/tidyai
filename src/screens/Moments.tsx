import { useState } from "react";
import { MomentCard } from "../components/MomentCard";
import { album, type Kept } from "../lib/album";
import type { Moment } from "../lib/pictures";
import { countOf } from "../lib/service";
import { MemoryEditor } from "./MemoryEditor";

interface Props {
  folder: string;
  moments: Moment[];
  /** The same moments as TidyAI keeps them. Empty if they couldn't be kept. */
  kept: Kept[];
  /** One memory from photos the user selected, instead of moments TidyAI found. */
  chosen: boolean;
  note: string;
  onBack: () => void;
  onHistory: () => void;
}

/** What a search for moments found. */
export function Moments({ folder, moments, kept, chosen, note, onBack, onHistory }: Props) {
  const [open, setOpen] = useState<number | null>(chosen ? 0 : null);
  const [now, setNow] = useState(kept);

  function close() {
    setOpen(null);
    // Something may have been made from it.
    album.list().then(
      (all) => setNow((before) => before.map((k) => all.find((a) => a.id === k.id) ?? k)),
      () => {},
    );
  }

  if (open !== null) {
    return <MemoryEditor folder={folder} moment={moments[open]} kept={now[open] ?? null} onBack={chosen ? onBack : close} onHistory={onHistory} />;
  }
  return (
    <main className="main">
      <header className="row" style={{ flexWrap: "wrap" }}>
        <div className="spacer">
          <h1 className="h1">Moments</h1>
          <p className="muted">
            {countOf(moments.length, "moment")} to look back at. {note}
          </p>
        </div>
        <button type="button" className="btn" onClick={onBack}>
          Back to pictures
        </button>
      </header>
      <ul className="moment-grid">
        {moments.map((m, i) => (
          <li key={`${m.kind} ${m.title} ${m.photos[0].path}`}>
            <MomentCard title={m.title} detail={m.subtitle} photos={m.photos} made={now[i]?.made.length} onOpen={() => setOpen(i)} />
          </li>
        ))}
      </ul>
      <p className="small">
        Choose one to make a collage, a framed photo or a video.
        {now.length > 0 && " TidyAI keeps these under Memories in the menu, so you don’t have to search again."} Nothing is made or shared until you say so.
      </p>
    </main>
  );
}
