import { useEffect, useState, type FormEvent } from "react";
import { canAsk, downloadPercent, formatTimeLeft, tidy, useModelStatus } from "../lib/service";
import type { Suggestion, SuggestionId } from "../lib/types";
import { Icon, type IconName } from "./Icon";
import { WorkProgress } from "./WorkProgress";

export function ProgressBar({ value, label }: { value: number | null; label: string }) {
  if (value === null) {
    return (
      <div className="progress indeterminate" role="progressbar" aria-label={label}>
        <span />
      </div>
    );
  }
  return (
    <div className="progress" role="progressbar" aria-label={label} aria-valuenow={value} aria-valuemin={0} aria-valuemax={100}>
      <span style={{ width: `${value}%` }} />
    </div>
  );
}

/** Slim bar shown on first-run screens while the model downloads. */
export function DownloadBar() {
  const status = useModelStatus();
  if (status.state !== "downloading") return null;
  const pct = downloadPercent(status);
  return (
    <div className="download-bar">
      <Icon name="download" />
      <strong>AI model {pct}%</strong>
      <ProgressBar value={pct} label="AI model download" />
      <span className="muted">{status.paused ? "paused" : formatTimeLeft(status.secondsLeft)}</span>
    </div>
  );
}

export const suggestionIcons: Record<SuggestionId, IconName> = {
  sort_by_type: "grid",
  sort_all_by_type: "grid",
  group_by_month: "calendar",
  group_all_by_month: "calendar",
  photos_by_month: "calendar",
  installers_aside: "disk",
  largest_files: "bars",
  oldest_files: "clock",
  rename_screenshots: "rename",
  rename_by_content: "sparkle",
  find_duplicates: "copy",
};

export function SuggestionCard({ suggestion, onPick, disabled }: { suggestion: Suggestion; onPick: () => void; disabled?: boolean }) {
  return (
    <button type="button" className="suggestion" onClick={onPick} disabled={disabled}>
      <span className="tile-icon">
        <Icon name={suggestionIcons[suggestion.id]} size={20} />
      </span>
      <span className="stack" style={{ gap: 2, minWidth: 0 }}>
        <span className="title">{suggestion.title}</span>
        {suggestion.habit && <span className="pill habit">You do this often</span>}
        {suggestion.reason && <span className="reason">{suggestion.reason}</span>}
        <span className="small">{suggestion.detail}</span>
      </span>
    </button>
  );
}

/** What to do first, and everything else that would do something here. */
export function SuggestionLists({ suggestions, onPick, disabled }: { suggestions: Suggestion[]; onPick: (s: Suggestion) => void; disabled?: boolean }) {
  const first = suggestions.filter((s) => s.recommended);
  const rest = suggestions.filter((s) => !s.recommended);
  const cards = (list: Suggestion[]) => list.map((s) => <SuggestionCard key={s.id} suggestion={s} onPick={() => onPick(s)} disabled={disabled} />);
  return (
    <>
      <div className="stack" style={{ gap: 10 }}>
        {cards(first)}
      </div>
      {rest.length > 0 && (
        <>
          <h3 className="h3">Other things you can do</h3>
          <div className="grid-3">{cards(rest)}</div>
        </>
      )}
    </>
  );
}

/**
 * The "Ask TidyAI" box. Typed requests need the AI model, so until it is ready the
 * box explains why and points back at the suggestions, which work without it.
 */
interface RequestBoxProps {
  folder: string;
  folderName: string;
  onSubmit: (text: string) => Promise<void>;
}

export function RequestBox({ folder, folderName, onSubmit }: RequestBoxProps) {
  const status = useModelStatus();
  const ready = canAsk(status);
  const [recent, setRecent] = useState<string[]>([]);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    tidy.recentRequests(folder).then(setRecent).catch(() => {});
  }, [folder]);

  let note = "Describe what you want, and TidyAI will show a preview first.";
  if (status.state === "downloading") {
    note = `The AI model is still downloading (${downloadPercent(status)}%). You can use the suggestions above right now.`;
  } else if (status.state === "warming_up") {
    note = "The AI model is getting ready. You can type your request now.";
  } else if (!ready) {
    note = "Typed requests need the AI model. The suggestions above work without it.";
  }

  function submit(e: FormEvent) {
    e.preventDefault();
    void send(text.trim());
  }

  async function send(request: string) {
    if (!ready || !request || busy) return;
    setText(request);
    setBusy(true);
    setError(null);
    try {
      await onSubmit(request);
      setText("");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className="stack" style={{ gap: 8 }} onSubmit={submit}>
      <label htmlFor="request" className="h2" style={{ fontSize: 14 }}>
        Ask TidyAI
      </label>
      <div className={`request-box${ready ? "" : " waiting"}`}>
        <Icon name="sparkle" />
        <input
          id="request"
          value={text}
          onChange={(e) => setText(e.currentTarget.value)}
          placeholder={ready ? "Try: rename my screenshots by date" : `Ask TidyAI to do something with ${folderName}`}
          disabled={!ready || busy}
          aria-describedby="request-note"
          autoComplete="off"
          onFocus={() => status.state === "asleep" && void tidy.wakeModel()}
        />
        <button type="submit" className="send-btn" aria-label="Send" disabled={!ready || busy || !text.trim()}>
          <Icon name="send" />
        </button>
      </div>
      {error ? (
        <p className="error-text" role="alert">
          {error}
        </p>
      ) : (
        <p id="request-note" className="small" aria-live="polite">
          {busy ? (status.state === "ready" ? "Working out a plan…" : "Starting the AI model. The first request takes longer.") : note}
        </p>
      )}
      {busy && <WorkProgress />}
      {ready && recent.length > 0 && (
        <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
          <span className="small">Ask again:</span>
          {recent.map((r) => (
            <button key={r} type="button" className="chip" disabled={busy} onClick={() => void send(r)}>
              {r}
            </button>
          ))}
        </div>
      )}
    </form>
  );
}
