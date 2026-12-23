import { describeModel } from "../lib/service";
import type { FoundModel } from "../lib/types";

interface Props {
  models: FoundModel[];
  selected: string | null;
  onSelect: (path: string) => void;
  /** The model file TidyAI is using now, marked "In use". */
  inUse?: string | null;
}

/** Model files already on this computer, as a radio list. */
export function ModelPicker({ models, selected, onSelect, inUse }: Props) {
  return (
    <div className="model-list" role="radiogroup" aria-label="Models found on this computer">
      {models.map((m) => (
        <label key={m.path} className="model-option" data-checked={selected === m.path || undefined}>
          <input type="radio" name="found-model" checked={selected === m.path} onChange={() => onSelect(m.path)} />
          <span className="stack" style={{ gap: 2, minWidth: 0 }}>
            <span className="row" style={{ gap: 8 }}>
              <strong>{describeModel(m)}</strong>
              {inUse === m.path ? (
                <span className="pill">In use</span>
              ) : (
                m.recommended && <span className="pill neutral">Good fit</span>
              )}
            </span>
            <span className="small">From {m.source}</span>
            <span className="small path" title={m.path}>
              {m.path}
            </span>
          </span>
        </label>
      ))}
    </div>
  );
}
