import { countOf } from "../lib/service";
import { Thumb } from "./Thumb";

interface Props {
  title: string;
  /** Under the title, before the number of photos. */
  detail: string;
  photos: { path: string }[];
  /** How many pictures and videos were made from it. */
  made?: number;
  disabled?: boolean;
  onOpen: () => void;
}

/** A moment with its first photos. */
export function MomentCard({ title, detail, photos, made = 0, disabled, onOpen }: Props) {
  return (
    <button type="button" className="moment-card" disabled={disabled} onClick={onOpen}>
      <span className="moment-photos" data-count={Math.min(photos.length, 4)}>
        {photos.slice(0, 4).map((p) => (
          <Thumb key={p.path} path={p.path} max={480} />
        ))}
      </span>
      <span className="stack moment-text">
        <strong>{title}</strong>
        <span className="small">{[detail, countOf(photos.length, "photo"), made > 0 && `${made} made`].filter(Boolean).join(" · ")}</span>
      </span>
    </button>
  );
}
