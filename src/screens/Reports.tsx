import { useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { ProgressBar } from "../components/ui";
import { countOf, errorText, formatBytes, tidy, useReportStatus } from "../lib/service";
import type { AllowedFolder, RenderedReport, ReportStatus } from "../lib/types";

/** Analyze any folder and share the result. Reads only, and needs no AI model. */
export function Reports({ folders }: { folders: AllowedFolder[] }) {
  const status = useReportStatus();
  const [error, setError] = useState<string | null>(null);

  async function run(action: () => Promise<unknown>) {
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
    }
  }

  const choose = () =>
    run(async () => {
      const path = await tidy.chooseReportFolder();
      if (path) await tidy.startReport(path);
    });
  const close = () => run(tidy.closeReport);

  if (!status) return <main className="main" aria-busy="true" />;
  if (status.state === "ready") return <ReportView status={status} onClose={close} />;
  if (status.state === "running") return <Running status={status} onStop={close} />;

  const problem = error ?? (status.state === "failed" ? status.message : null);
  return (
    <main className="main">
      <header className="stack" style={{ gap: 4 }}>
        <h1 className="h1">Folder reports</h1>
        <p className="muted">See what fills up any folder, then save the result as a file you can send to anyone.</p>
      </header>
      <section className="card empty">
        <span className="tile-icon lg">
          <Icon name="bars" size={24} />
        </span>
        <h2 className="h2">Which folder do you want a report on?</h2>
        <p className="small">TidyAI looks through all its subfolders. It only reads, so no file is moved or changed.</p>
        <button type="button" className="btn btn-primary" onClick={choose}>
          Choose a folder…
        </button>
        {problem && (
          <p className="error-text" role="alert">
            {problem}
          </p>
        )}
      </section>
      {folders.length > 0 && (
        <section className="stack" style={{ gap: 10 }} aria-labelledby="report-folders">
          <h2 id="report-folders" className="h2">
            Or use one of your TidyAI folders
          </h2>
          <div className="grid-3">
            {folders.map((f) => (
              <button key={f.path} type="button" className="suggestion" onClick={() => run(() => tidy.startReport(f.path))}>
                <span className="tile-icon">
                  <Icon name="folder" size={20} />
                </span>
                <span className="stack" style={{ minWidth: 0 }}>
                  <span className="title">{f.name}</span>
                  <span className="small report-path">{f.path}</span>
                </span>
              </button>
            ))}
          </div>
        </section>
      )}
    </main>
  );
}

function Running({ status, onStop }: { status: Extract<ReportStatus, { state: "running" }>; onStop: () => void }) {
  const detail = status.comparing
    ? `Looking for identical copies · ${formatBytes(status.bytes)} compared`
    : `${countOf(status.files, "file")} · ${formatBytes(status.bytes)} so far`;
  return (
    <main className="main">
      <h1 className="h1">Analyzing {status.folderName}</h1>
      <section className="card stack" style={{ gap: 14 }}>
        <ProgressBar value={null} label={`Analyzing ${status.folderName}`} />
        <div className="row">
          <p className="small spacer">{detail}</p>
          <button type="button" className="btn btn-sm" onClick={onStop}>
            Stop
          </button>
        </div>
      </section>
    </main>
  );
}

function ReportView({ status, onClose }: { status: Extract<ReportStatus, { state: "ready" }>; onClose: () => void }) {
  // Off by default: a report is made to be passed on, and names can be private.
  const [showNames, setShowNames] = useState(false);
  const [rendered, setRendered] = useState<RenderedReport | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setSaved(null);
    setCopied(false);
    tidy
      .renderReport(showNames)
      .then((r) => live && setRendered(r))
      .catch((err) => live && setError(errorText(err)));
    return () => {
      live = false;
    };
  }, [showNames, status]);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  const save = () =>
    run(async () => {
      const name = await tidy.saveReport(showNames);
      if (name) setSaved(name);
    });
  const copy = () =>
    run(async () => {
      if (!rendered) return;
      await navigator.clipboard.writeText(rendered.text);
      setCopied(true);
    });

  return (
    <main className="main report">
      <header className="row">
        <div className="spacer" style={{ minWidth: 0 }}>
          <h1 className="h1">{status.folderName}</h1>
          <div className="small report-path">{status.path}</div>
        </div>
        <button type="button" className="btn" onClick={onClose}>
          New report
        </button>
        <button type="button" className="btn" onClick={copy} disabled={busy || !rendered}>
          {copied ? "Copied" : "Copy summary"}
        </button>
        <button type="button" className="btn btn-primary" onClick={save} disabled={busy || !rendered}>
          <Icon name="download" />
          Save to share
        </button>
      </header>
      <div className="row">
        <button
          type="button"
          role="switch"
          className="switch"
          aria-checked={showNames}
          aria-labelledby="names-label"
          aria-describedby="names-note"
          onClick={() => setShowNames(!showNames)}
          disabled={busy}
        >
          <span />
        </button>
        <div>
          <div id="names-label" style={{ fontSize: 14, fontWeight: 600 }}>
            Include file and folder names
          </div>
          <div id="names-note" className="small">
            {showNames
              ? "Anyone you send this to can read the names below. The folder’s full path is left out."
              : "Names are left out, so the report is safer to send. The preview below is exactly what others will see."}
          </div>
        </div>
      </div>
      {saved && (
        <div className="banner" role="status">
          <Icon name="check" />
          <span className="spacer">Saved as {saved}. It opens in any browser, on a phone or computer.</span>
          <button type="button" className="btn btn-sm" onClick={() => run(tidy.revealReport)}>
            Show in folder
          </button>
        </div>
      )}
      {error && (
        <p className="error-text" role="alert">
          {error}
        </p>
      )}
      {/* Sandboxed with no permissions: the page is plain HTML and must stay inert. */}
      <iframe className="report-frame" title="Report preview" sandbox="" srcDoc={rendered?.html ?? ""} />
    </main>
  );
}
