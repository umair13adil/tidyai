import { useCallback, useEffect, useState } from "react";
import { Sidebar, type Section } from "./components/Sidebar";
import { tidy } from "./lib/service";
import type { AllowedFolder, PlanPreview, RunResult } from "./lib/types";
import { Done } from "./screens/Done";
import { History } from "./screens/History";
import { PickFolder } from "./screens/PickFolder";
import { Preview } from "./screens/Preview";
import { Reports } from "./screens/Reports";
import { Settings } from "./screens/Settings";
import { Snapshot } from "./screens/Snapshot";
import { Welcome } from "./screens/Welcome";

type Stage = "loading" | "welcome" | "pick" | "app";
type HomeView = { kind: "snapshot" } | { kind: "preview"; plan: PlanPreview } | { kind: "done"; result: RunResult; renamed: boolean };

export default function App() {
  const [stage, setStage] = useState<Stage>("loading");
  const [section, setSection] = useState<Section>("home");
  const [folders, setFolders] = useState<AllowedFolder[]>([]);
  const [folder, setFolder] = useState<string | null>(null);
  const [home, setHome] = useState<HomeView>({ kind: "snapshot" });

  const refreshFolders = useCallback(async () => {
    const info = await tidy.launchInfo();
    setFolders(info.folders);
    setFolder((current) => (current && info.folders.some((f) => f.path === current) ? current : (info.folders.find((f) => f.path === info.lastFolder)?.path ?? info.folders[0]?.path ?? null)));
    return info;
  }, []);

  // Returning users go straight to their first folder. First run starts at
  // Welcome, unless a model is already set up and only the folder is missing.
  useEffect(() => {
    Promise.all([refreshFolders(), tidy.getModel()])
      .then(([info, model]) => setStage(!info.firstRun ? "app" : model.path ? "pick" : "welcome"))
      .catch(() => setStage("welcome"));
  }, [refreshFolders]);

  const openFolder = (path: string) => {
    setFolder(path);
    setHome({ kind: "snapshot" });
    setSection("home");
  };

  if (stage === "loading") {
    return <div className="app" aria-busy="true" />;
  }

  if (stage === "welcome") {
    return (
      <div className="app">
        <div className="first-run">
          <Welcome onStart={() => setStage("pick")} />
        </div>
      </div>
    );
  }

  if (stage === "pick") {
    return (
      <div className="app">
        <div className="first-run">
          <PickFolder
            onPicked={async (path) => {
              await refreshFolders();
              openFolder(path);
              setStage("app");
            }}
          />
        </div>
      </div>
    );
  }

  let content;
  if (section === "reports") {
    content = <Reports folders={folders} />;
  } else if (section === "history") {
    content = <History />;
  } else if (section === "settings") {
    content = <Settings onFoldersChanged={refreshFolders} />;
  } else if (!folder) {
    content = (
      <main className="main">
        <div className="card empty">
          <p className="h2">No folders yet</p>
          <p className="small">Add a folder and TidyAI will show what is in it.</p>
          <button type="button" className="btn btn-primary" onClick={() => setStage("pick")}>
            Add folder
          </button>
        </div>
      </main>
    );
  } else if (home.kind === "preview") {
    const renamed = home.plan.skill.startsWith("rename");
    content = (
      <Preview
        plan={home.plan}
        onCancel={() => setHome({ kind: "snapshot" })}
        onApplied={(result) => setHome({ kind: "done", result, renamed })}
        onRestyled={(plan) => setHome({ kind: "preview", plan })}
      />
    );
  } else if (home.kind === "done") {
    content = (
      <Done
        result={home.result}
        renamed={home.renamed}
        folder={folder}
        onPreview={(plan) => setHome({ kind: "preview", plan })}
        onHistory={() => setSection("history")}
      />
    );
  } else {
    content = <Snapshot folder={folder} onPreview={(plan) => setHome({ kind: "preview", plan })} onChangeFolder={() => setStage("pick")} />;
  }

  return (
    <div className="app">
      <Sidebar
        section={section}
        onNavigate={setSection}
        folders={folders.map((f) => ({ id: f.path, name: f.name }))}
        activeFolderId={folder}
        onOpenFolder={openFolder}
        onAddFolder={() => setStage("pick")}
      />
      <div className="stack spacer" style={{ minWidth: 0 }}>
        {content}
      </div>
    </div>
  );
}
