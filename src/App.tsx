import { useState } from "react";
import { Sidebar, type Section } from "./components/Sidebar";
import type { PlanPreview, RunResult, SuggestedFolder } from "./lib/types";
import { Done } from "./screens/Done";
import { History } from "./screens/History";
import { PickFolder } from "./screens/PickFolder";
import { Preview } from "./screens/Preview";
import { Settings } from "./screens/Settings";
import { Snapshot } from "./screens/Snapshot";
import { Welcome } from "./screens/Welcome";

type Stage = "welcome" | "pick" | "app";
type HomeView = { kind: "snapshot" } | { kind: "preview"; plan: PlanPreview } | { kind: "done"; result: RunResult };

export default function App() {
  const [stage, setStage] = useState<Stage>("welcome");
  const [section, setSection] = useState<Section>("home");
  const [folders, setFolders] = useState<SuggestedFolder[]>([]);
  const [folderId, setFolderId] = useState<string | null>(null);
  const [home, setHome] = useState<HomeView>({ kind: "snapshot" });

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
            onPicked={(folder) => {
              setFolders((list) => (list.some((f) => f.id === folder.id) ? list : [...list, folder]));
              setFolderId(folder.id);
              setHome({ kind: "snapshot" });
              setSection("home");
              setStage("app");
            }}
          />
        </div>
      </div>
    );
  }

  const openFolder = (id: string) => {
    setFolderId(id);
    setHome({ kind: "snapshot" });
    setSection("home");
  };

  let content;
  if (section === "history") {
    content = <History />;
  } else if (section === "settings") {
    content = <Settings />;
  } else if (folderId && home.kind === "preview") {
    content = <Preview plan={home.plan} onCancel={() => setHome({ kind: "snapshot" })} onApplied={(result) => setHome({ kind: "done", result })} />;
  } else if (folderId && home.kind === "done") {
    content = (
      <Done
        result={home.result}
        folderId={folderId}
        onPreview={(plan) => setHome({ kind: "preview", plan })}
        onHistory={() => setSection("history")}
      />
    );
  } else if (folderId) {
    content = <Snapshot folderId={folderId} onPreview={(plan) => setHome({ kind: "preview", plan })} onChangeFolder={() => setStage("pick")} />;
  }

  return (
    <div className="app">
      <Sidebar
        section={section}
        onNavigate={setSection}
        folders={folders}
        activeFolderId={folderId}
        onOpenFolder={openFolder}
        onAddFolder={() => setStage("pick")}
      />
      <div className="stack spacer" style={{ minWidth: 0 }}>
        {content}
      </div>
    </div>
  );
}
