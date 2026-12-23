import { useEffect, useState } from "react";
import { countOf, errorText, tidy } from "../lib/service";
import type { Memory } from "../lib/types";

/** Shows what TidyAI learned from repeated tasks, with a switch and a clear button. */
export function MemoryCard() {
  const [memory, setMemory] = useState<Memory | null>(null);
  const [error, setError] = useState<string | null>(null);

  const update = (next: Promise<Memory>) => {
    setError(null);
    next.then(setMemory).catch((err) => setError(errorText(err)));
  };
  useEffect(() => update(tidy.memory()), []);

  return (
    <section className="card section" aria-labelledby="memory-title">
      <div>
        <h2 id="memory-title" className="h2">
          What TidyAI remembers
        </h2>
        <p className="small">Tasks you repeat are suggested first, and your latest requests are one click away. This stays on this computer.</p>
      </div>
      {memory && (
        <>
          <label className="choice">
            <input type="checkbox" checked={memory.on} onChange={(e) => update(tidy.setMemoryOn(e.target.checked))} />
            Remember what I do
          </label>
          {memory.tasks.length > 0 && (
            <dl style={{ margin: 0 }}>
              {memory.tasks.slice(0, 5).map((t) => (
                <div key={`${t.folderName}-${t.label}`} className="kv">
                  <dt>
                    {t.label} in {t.folderName}
                  </dt>
                  <dd>{countOf(t.count, "time")}</dd>
                </div>
              ))}
            </dl>
          )}
          {memory.tasks.length === 0 && memory.requests === 0 ? (
            <p className="small">Nothing yet.</p>
          ) : (
            <div>
              <button type="button" className="btn btn-sm" onClick={() => update(tidy.clearMemory())}>
                Forget all of it
              </button>
            </div>
          )}
        </>
      )}
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
