import { useCallback, useEffect, useRef, useState } from "react";
import { DropFolder } from "./components/DropFolder";
import { Sidebar, sections, type Section } from "./components/Sidebar";
import { album } from "./lib/album";
import { errorText, tidy, useRefresh } from "./lib/service";
import { useShortcuts } from "./lib/shortcuts";
import type { AllowedFolder, PlanPreview, RunResult } from "./lib/types";
import { Done } from "./screens/Done";
import { History } from "./screens/History";
import { Images } from "./screens/Images";
import { Memories } from "./screens/Memories";
import { PickFolder } from "./screens/PickFolder";
import { Preview } from "./screens/Preview";
import { Reports } from "./screens/Reports";
import { Settings } from "./screens/Settings";
import { Snapshot } from "./screens/Snapshot";
import { Videos } from "./screens/Videos";
import { Welcome } from "./screens/Welcome";

type Stage = "loading" | "welcome" | "pick" | "app";
type HomeView = { kind: "snapshot" } | { kind: "preview"; plan: PlanPreview } | { kind: "done"; result: RunResult; renamed: boolean };

export default function App() {
  const [stage, setStage] = useState<Stage>("loading");
  const [section, setSection] = useState<Section>("home");
  const [folders, setFolders] = useState<AllowedFolder[]>([]);
  const [folder, setFolder] = useState<string | null>(null);
  const [home, setHome] = useState<HomeView>({ kind: "snapshot" });

  const [imagesOpened, setImagesOpened] = useState(false);
  if (section === "images" && !imagesOpened) setImagesOpened(true);
  const [videosOpened, setVideosOpened] = useState(false);
  if (section === "videos" && !videosOpened) setVideosOpened(true);

  const [memoriesOpened, setMemoriesOpened] = useState(false);
  if (section === "memories" && !memoriesOpened) setMemoriesOpened(true);

  // Memories follow the photos that TidyAI moves.
  const { moved } = useRefresh();
  const [memoryScan, setMemoryScan] = useState(0);
  useEffect(() => {
    album
      .moved([...moved])
      .catch(() => {})
      .then(() => setMemoryScan((n) => n + 1));
  }, [moved, folders]);

  // Changes to scan the folder on screen again.
  const [scan, setScan] = useState(0);
  const [openError, setOpenError] = useState<string | null>(null);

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
      .then(async ([info, model]) => {
        if (info.firstRun && !model.path) return setStage("welcome");
        // The model was skipped before, or its file is gone. Use one that is here.
        if (!model.path) tidy.autoSelectModel().catch(() => {});
        if (!(await openRequested())) setStage(info.firstRun ? "pick" : "app");
      })
      .catch(() => setStage("welcome"));
  }, [refreshFolders]);

  const openFolder = (path: string) => {
    setFolder(path);
    setHome({ kind: "snapshot" });
    setSection("home");
  };

  async function rescan() {
    if (!folder) return;
    // If this fails, so does the scan, and that says why.
    await tidy.rescanFolder(folder).catch(() => {});
    setScan((n) => n + 1);
  }

  /** Adds a folder that was dropped on the window or opened from the file manager. */
  async function addAndOpen(path: string): Promise<boolean> {
    setOpenError(null);
    try {
      await tidy.addFolder(path);
      await refreshFolders();
      openFolder(path);
      setStage("app");
      return true;
    } catch (err) {
      setOpenError(errorText(err));
      return false;
    }
  }

  /** Opens the folder TidyAI was started with. False if there is none. */
  async function openRequested(): Promise<boolean> {
    const path = await tidy.takeOpenedFolder();
    return path !== null && (await addAndOpen(path));
  }

  // During Welcome the request waits until that step is finished.
  const requested = useRef(() => {});
  requested.current = () => {
    if (stage === "app" || stage === "pick") openRequested();
  };
  useEffect(() => {
    const stop = tidy.onFolderOpened(() => requested.current());
    return () => {
      stop.then((off) => off());
    };
  }, []);

  useShortcuts({
    addFolder: () => {
      if (stage !== "app") return;
      setOpenError(null);
      setStage("pick");
    },
    section: (i) => stage === "app" && setSection(sections[i].id),
    rescan: () => {
      if (stage === "app" && section === "home" && home.kind === "snapshot") void rescan();
    },
  });

  const openErrorToast = openError && (
    <div className="toast" role="alert">
      <span>{openError}</span>
      <button type="button" className="btn btn-sm" onClick={() => setOpenError(null)}>
        Close
      </button>
    </div>
  );

  if (stage === "loading") {
    return <div className="app" aria-busy="true" />;
  }

  if (stage === "welcome") {
    return (
      <div className="app">
        <div className="first-run">
          <Welcome
            onStart={async () => {
              if (!(await openRequested())) setStage("pick");
            }}
          />
        </div>
      </div>
    );
  }

  if (stage === "pick") {
    return (
      <div className="app">
        <div className="first-run">
          <PickFolder
            onCancel={folders.length > 0 ? () => setStage("app") : undefined}
            onPicked={async (path) => {
              await refreshFolders();
              openFolder(path);
              setStage("app");
            }}
          />
        </div>
        <DropFolder onDrop={addAndOpen} />
        {openErrorToast}
      </div>
    );
  }

  let content;
  if (section === "images" || section === "videos" || section === "memories") {
    content = null;
  } else if (section === "reports") {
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
          <p className="small">Add a folder, or drop one on this window, and TidyAI will show what is in it.</p>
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
        onBack={() => setHome({ kind: "snapshot" })}
        onHistory={() => setSection("history")}
      />
    );
  } else {
    content = <Snapshot key={scan} folder={folder} onPreview={(plan) => setHome({ kind: "preview", plan })} onChangeFolder={() => setStage("pick")} onRescan={() => void rescan()} />;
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
        {/* Stays mounted once opened, because looking at many pictures takes minutes. */}
        {imagesOpened && (
          <div className="stack spacer" style={{ minHeight: 0, display: section === "images" ? undefined : "none" }}>
            <Images folders={folders} startFolder={folder} onFoldersChanged={refreshFolders} onHistory={() => setSection("history")} />
          </div>
        )}
        {videosOpened && (
          <div className="stack spacer" style={{ minHeight: 0, display: section === "videos" ? undefined : "none" }}>
            <Videos folders={folders} startFolder={folder} onFoldersChanged={refreshFolders} onHistory={() => setSection("history")} />
          </div>
        )}
        {memoriesOpened && (
          <div className="stack spacer" style={{ minHeight: 0, display: section === "memories" ? undefined : "none" }}>
            <Memories visible={section === "memories"} scan={memoryScan} onImages={() => setSection("images")} onHistory={() => setSection("history")} />
          </div>
        )}
      </div>
      <DropFolder onDrop={addAndOpen} />
      {openErrorToast}
    </div>
  );
}
