import { useCallback, useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { MadeTile } from "../components/MadeTile";
import { MomentCard } from "../components/MomentCard";
import { album, type Kept } from "../lib/album";
import type { Moment } from "../lib/pictures";
import { countOf, errorText } from "../lib/service";
import { MemoryEditor } from "./MemoryEditor";

/** How many finished files show at first. */
const RECENT = 6;

interface Props {
  visible: boolean;
  /** Changes when files or folders may have changed. */
  scan: unknown;
  onImages: () => void;
  onHistory: () => void;
}

/** Everything TidyAI found or made before, ready to open or share again. */
export function Memories({ visible, scan, onImages, onHistory }: Props) {
  const [all, setAll] = useState<Kept[] | null>(null);
  const [open, setOpen] = useState<{ kept: Kept; moment: Moment } | null>(null);
  const [opening, setOpening] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [every, setEvery] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => album.list().then(setAll, (err) => setError(errorText(err))), []);
  useEffect(() => {
    if (visible) void load();
  }, [visible, scan, load]);

  async function openMemory(kept: Kept) {
    setOpening(kept.id);
    setError(null);
    try {
      setOpen({ kept, moment: { kind: kept.kind, title: kept.title, subtitle: kept.subtitle, photos: await album.open(kept) } });
    } catch (err) {
      setError(errorText(err));
    } finally {
      setOpening(null);
    }
  }

  async function remove(id: string) {
    setError(null);
    try {
      await album.remove(id);
      setRemoving(null);
      await load();
    } catch (err) {
      setError(errorText(err));
    }
  }

  if (open) {
    const back = () => {
      setOpen(null);
      void load();
    };
    return <MemoryEditor folder={open.kept.folder} moment={open.moment} kept={open.kept} onBack={back} onHistory={onHistory} />;
  }

  const files = (all ?? [])
    .filter((m) => !m.away)
    .flatMap((m) => m.made.map((work) => ({ work, title: m.setup?.title || m.title })))
    .sort((a, b) => b.work.at - a.work.at);
  return (
    <main className="main">
      <header className="row" style={{ flexWrap: "wrap" }}>
        <div className="spacer">
          <h1 className="h1">Memories</h1>
          <p className="muted">Moments TidyAI found and what you made from them. They stay on this computer.</p>
        </div>
        {all && all.length > 0 && (
          <button type="button" className="btn" onClick={onImages}>
            <Icon name="sparkle" />
            Find more in Images
          </button>
        )}
      </header>
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}

      {all?.length === 0 && (
        <div className="card empty">
          <span className="tile-icon lg">
            <Icon name="heart" size={24} />
          </span>
          <p className="h2">No memories yet</p>
          <p className="small">Open a folder with photos of people in Images, choose the Memories tab there, then Find moments. TidyAI keeps what it finds here.</p>
          <button type="button" className="btn btn-primary" onClick={onImages}>
            Go to Images
          </button>
        </div>
      )}

      {files.length > 0 && (
        <section className="stack" style={{ gap: 12 }} aria-labelledby="ready-title">
          <div className="row">
            <h2 id="ready-title" className="h2 spacer">
              Ready to share
            </h2>
            {files.length > RECENT && (
              <button type="button" className="link-btn" onClick={() => setEvery(!every)}>
                {every ? "Show fewer" : `Show all ${files.length}`}
              </button>
            )}
          </div>
          <ul className="made-grid">
            {files.slice(0, every ? files.length : RECENT).map(({ work, title }) => (
              <MadeTile key={work.path} work={work} title={title} />
            ))}
          </ul>
        </section>
      )}

      {all && all.length > 0 && (
        <section className="stack" style={{ gap: 12 }} aria-labelledby="moments-title">
          <h2 id="moments-title" className="h2">
            {countOf(all.length, "moment")}
          </h2>
          <ul className="moment-grid">
            {all.map((m) => (
              <li key={m.id} className="stack" style={{ gap: 6 }}>
                <MomentCard
                  title={m.title}
                  detail={opening === m.id ? "Opening…" : m.subtitle}
                  photos={m.away ? [] : m.photos}
                  made={m.made.length}
                  disabled={opening !== null || m.away !== null || m.photos.length === 0}
                  onOpen={() => void openMemory(m)}
                />
                <div className="row small moment-foot">
                  {removing === m.id ? (
                    <>
                      <span className="spacer">Take it off this list? Your photos and saved files stay.</span>
                      <button type="button" className="link-btn" onClick={() => void remove(m.id)}>
                        Remove
                      </button>
                      <button type="button" className="link-btn" onClick={() => setRemoving(null)}>
                        Keep
                      </button>
                    </>
                  ) : (
                    <>
                      <span className="spacer">{m.away ?? (m.photos.length === 0 ? "Its photos were moved or deleted." : m.missing > 0 ? `${m.folderName}. ${countOf(m.missing, "photo")} missing.` : m.folderName)}</span>
                      <button type="button" className="link-btn" aria-label={`Remove ${m.title}`} onClick={() => setRemoving(m.id)}>
                        Remove
                      </button>
                    </>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}
    </main>
  );
}
