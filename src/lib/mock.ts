// In-memory stand-in for the Rust core, used until the real commands exist.
// Nothing here touches the file system or the network.
//
// Add `?model=failed`, `?model=disk` or `?model=basic` to the dev URL to see
// the other AI model states.

import type { TidyService } from "./service";
import type {
  FolderSnapshot,
  HistoryRun,
  ModelInfo,
  ModelStatus,
  PlanPreview,
  Settings,
  SuggestedFolder,
  Suggestion,
  SuggestionId,
} from "./types";

const GB = 1e9;
const MODEL_BYTES = 2.5 * GB;
const SMALL_MODEL_BYTES = 1.1 * GB;
const DOWNLOAD_SECONDS = 40;
const WARM_UP_MS = 3000;

const scenario = new URLSearchParams(globalThis.location?.search ?? "").get("model");
const isMac = /Mac/i.test(globalThis.navigator?.userAgent ?? "");

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

// ---------------------------------------------------------------- model ----

let status: ModelStatus = { state: "not_started" };
let tier: ModelInfo["tier"] = scenario === "basic" ? "basic" : "standard";
const listeners = new Set<(s: ModelStatus) => void>();
let timer: ReturnType<typeof setInterval> | undefined;

function setStatus(next: ModelStatus) {
  status = next;
  listeners.forEach((l) => l(next));
}

function modelBytes() {
  return tier === "basic" ? SMALL_MODEL_BYTES : MODEL_BYTES;
}

function runDownload(fromBytes = 0) {
  clearInterval(timer);
  const total = modelBytes();
  const perTick = total / (DOWNLOAD_SECONDS * 4);
  let done = fromBytes;
  setStatus({ state: "downloading", downloadedBytes: done, totalBytes: total, secondsLeft: null, paused: false });
  timer = setInterval(() => {
    if (status.state !== "downloading" || status.paused) return;
    if (scenario === "failed" && done > total * 0.2) {
      clearInterval(timer);
      setStatus({ state: "failed", message: "Tidy tried twice, once from the mirror." });
      return;
    }
    done = Math.min(total, done + perTick);
    if (done >= total) {
      clearInterval(timer);
      setStatus({ state: "warming_up" });
      setTimeout(() => setStatus({ state: "ready" }), WARM_UP_MS);
      return;
    }
    setStatus({
      state: "downloading",
      downloadedBytes: done,
      totalBytes: total,
      secondsLeft: ((total - done) / perTick) * 0.25,
      paused: false,
    });
  }, 250);
}

// -------------------------------------------------------------- folders ----

const folders: SuggestedFolder[] = [
  { id: "downloads", name: "Downloads", path: "~/Downloads", note: "Usually the messiest folder.", fileCount: 1284, suggested: true },
  { id: "desktop", name: "Desktop", path: "~/Desktop", note: "Screenshots and quick saves.", fileCount: 212, suggested: false },
  { id: "documents", name: "Documents", path: "~/Documents", note: "Work and personal files.", fileCount: 3410, suggested: false },
];

const snapshots: Record<string, FolderSnapshot> = {
  downloads: {
    name: "Downloads",
    path: "~/Downloads",
    files: 1284,
    totalBytes: 14.2 * GB,
    oldest: "March 2019",
    summary: "Most are installers, PDFs and images. The oldest is from 2019.",
    byType: [
      { label: "Images", count: 401 },
      { label: "PDFs", count: 318 },
      { label: "Installers", count: 212 },
      { label: "Documents", count: 97 },
      { label: "Archives", count: 88 },
      { label: "Videos", count: 36 },
      { label: "Audio", count: 32 },
      { label: "Other", count: 100 },
    ],
  },
  desktop: {
    name: "Desktop",
    path: "~/Desktop",
    files: 212,
    totalBytes: 1.9 * GB,
    oldest: "June 2022",
    summary: "Most are screenshots and documents. The oldest is from 2022.",
    byType: [
      { label: "Images", count: 138 },
      { label: "Documents", count: 41 },
      { label: "PDFs", count: 19 },
      { label: "Other", count: 14 },
    ],
  },
  documents: {
    name: "Documents",
    path: "~/Documents",
    files: 3410,
    totalBytes: 22.6 * GB,
    oldest: "January 2016",
    summary: "Most are documents, PDFs and spreadsheets. The oldest is from 2016.",
    byType: [
      { label: "Documents", count: 1620 },
      { label: "PDFs", count: 904 },
      { label: "Images", count: 512 },
      { label: "Archives", count: 120 },
      { label: "Other", count: 254 },
    ],
  },
};

const suggestionList: Suggestion[] = [
  { id: "sort_by_type", title: "Sort by file type", detail: "", readOnly: false },
  { id: "group_by_month", title: "Group by month", detail: "", readOnly: false },
  { id: "largest_files", title: "Show the largest files", detail: "Top 20 use 6.1 GB · read only", readOnly: true },
  { id: "rename_screenshots", title: "Rename screenshots by date", detail: "38 screenshots", readOnly: false },
];

const LABELS: Record<SuggestionId, string> = {
  sort_by_type: "Sort by file type",
  group_by_month: "Group by month",
  largest_files: "Largest files",
  oldest_files: "Oldest files",
  rename_screenshots: "Rename screenshots by date",
};

function planFor(folderId: string, kind: SuggestionId): PlanPreview {
  const snap = snapshots[folderId] ?? snapshots.downloads;
  const sortable = snap.byType.filter((t) => t.label !== "Other");
  const before = [
    { name: "setup-zoom-6.2.exe", size: "84 MB" },
    { name: "invoice-0423.pdf", size: "212 KB" },
    { name: "IMG_2041.jpg", size: "3.1 MB" },
    { name: "holiday-2023.zip", size: "1.2 GB" },
    { name: "report-final-v3.docx", size: "88 KB" },
    { name: "Screen Recording 2025-06-02.mov", size: "640 MB" },
    { name: "invoice.pdf", size: "190 KB" },
  ];
  const base = { folderName: snap.name, before, beforeTotal: snap.files };

  if (kind === "oldest_files") {
    return {
      ...base,
      id: `${folderId}:${kind}`,
      label: LABELS[kind],
      title: `Oldest files in ${snap.name}`,
      moves: 0,
      newFolders: 0,
      unchanged: snap.files,
      groups: [
        {
          folder: `Oldest 20 files, from ${snap.oldest}`,
          count: 20,
          samples: [
            { name: "bank-statement-03.pdf", note: snap.oldest },
            { name: "setup-skype-7.4.exe", note: "May 2019" },
            { name: "IMG_0001.jpg", note: "August 2019" },
          ],
        },
      ],
      clashes: [],
    };
  }
  if (kind === "largest_files") {
    return {
      ...base,
      id: `${folderId}:${kind}`,
      label: LABELS[kind],
      title: `Largest files in ${snap.name}`,
      moves: 0,
      newFolders: 0,
      unchanged: snap.files,
      groups: [
        {
          folder: "Top 20 files, 6.1 GB",
          count: 20,
          samples: [
            { name: "holiday-2023.zip", note: "1.2 GB" },
            { name: "ubuntu-24.04.iso", note: "1.1 GB" },
            { name: "Screen Recording 2025-06-02.mov", note: "640 MB" },
          ],
        },
      ],
      clashes: [],
    };
  }
  if (kind === "rename_screenshots") {
    return {
      ...base,
      id: `${folderId}:${kind}`,
      label: LABELS[kind],
      title: `Rename screenshots in ${snap.name} by date`,
      moves: 38,
      newFolders: 0,
      unchanged: snap.files - 38,
      groups: [
        {
          folder: "Screenshots",
          count: 38,
          samples: [
            { name: "2025-06-02 14.31.07.png", note: "was Screenshot 1.png" },
            { name: "2025-06-03 09.12.44.png", note: "was Screenshot 2.png" },
          ],
        },
      ],
      clashes: [],
    };
  }
  if (kind === "group_by_month") {
    return {
      ...base,
      id: `${folderId}:${kind}`,
      label: LABELS[kind],
      title: `Group ${snap.name} by month`,
      moves: snap.files,
      newFolders: 64,
      unchanged: 0,
      groups: [
        { folder: "2026-12", count: 41, samples: [{ name: "invoice-1212.pdf" }] },
        { folder: "2026-11", count: 58, samples: [] },
        { folder: "2026-10", count: 33, samples: [] },
        { folder: "61 more months", count: snap.files - 132, samples: [] },
      ],
      clashes: [],
    };
  }
  const moves = sortable.reduce((n, t) => n + t.count, 0);
  return {
    ...base,
    id: `${folderId}:${kind}`,
    label: LABELS[kind],
    title: `Sort ${snap.name} by file type`,
    moves,
    newFolders: sortable.length,
    unchanged: snap.files - moves,
    groups: sortable.map((t) =>
      t.label === "PDFs"
        ? {
            folder: t.label,
            count: t.count,
            samples: [
              { name: "invoice-0423.pdf" },
              { name: "invoice (2).pdf", note: "renamed" },
              { name: `${t.count - 2} more` },
            ],
          }
        : { folder: t.label, count: t.count, samples: [] },
    ),
    clashes: [
      { from: "invoice.pdf", to: "PDFs/invoice (2).pdf" },
      { from: "IMG_0001.jpg", to: "Images/IMG_0001 (2).jpg" },
      { from: "notes.txt", to: "Documents/notes (2).txt" },
    ],
  };
}

// -------------------------------------------------------------- history ----

let runCounter = 0;
let history: HistoryRun[] = [
  {
    id: "run-renamed",
    title: "Renamed 42 screenshots by date",
    kind: "rename_screenshots",
    when: "Yesterday 18:05",
    day: "earlier",
    folderName: "Desktop",
    summary: "42 renames",
    status: "done",
    steps: [{ op: "rename", detail: "Screenshot 1.png → 2026-12-14 18.01.22.png" }],
    totalSteps: 42,
  },
  {
    id: "run-grouped",
    title: "Grouped Documents by year",
    kind: "group_by_month",
    when: "12 Dec",
    day: "earlier",
    folderName: "Documents",
    summary: "310 moves",
    status: "undone",
    undoneOn: "12 Dec",
    steps: [{ op: "move", detail: "taxes-2021.pdf → 2021/taxes-2021.pdf" }],
    totalSteps: 316,
  },
];

const timeNow = () => new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

// ------------------------------------------------------------- settings ----

let settings: Settings = {
  folders: [
    { name: "Downloads", path: "~/Downloads", blocked: false },
    { name: "Desktop", path: "~/Desktop", blocked: false },
    { name: "Documents", path: "~/Documents", blocked: isMac },
  ],
  crashReports: false,
  historyDays: 90,
  historyBytes: 2.4e6,
  version: "0.1.0",
};

// -------------------------------------------------------------- service ----

export const mockService: TidyService = {
  async getHardware() {
    return {
      machine: isMac ? "your Mac" : "this PC",
      memoryGb: tier === "basic" ? 4 : 16,
      gpu: isMac ? "Apple GPU" : "Intel Iris Xe graphics",
    };
  },

  async getModel() {
    return tier === "basic"
      ? { name: "Qwen3 1.7B Instruct", quant: "Q4_K_M", sizeBytes: SMALL_MODEL_BYTES, contextTokens: 4096, backend: "CPU", tier }
      : { name: "Qwen3 4B Instruct", quant: "Q4_K_M", sizeBytes: MODEL_BYTES, contextTokens: 4096, backend: isMac ? "GPU (Metal)" : "GPU (Vulkan)", tier };
  },

  modelStatus: () => status,
  onModelStatus(listener) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  startModelDownload() {
    if (status.state !== "not_started") return;
    if (scenario === "disk") {
      setStatus({ state: "low_disk", neededBytes: MODEL_BYTES + GB, freeBytes: 1.2 * GB, smallerModelBytes: SMALL_MODEL_BYTES });
      return;
    }
    runDownload();
  },
  pauseModelDownload(paused) {
    if (status.state === "downloading") setStatus({ ...status, paused });
  },
  retryModelDownload() {
    runDownload();
  },
  useSmallerModel() {
    tier = "basic";
    runDownload();
  },

  async suggestedFolders() {
    return folders;
  },
  async scanFolder(folderId) {
    await wait(400);
    return snapshots[folderId] ?? snapshots.downloads;
  },
  async suggestions(folderId) {
    const plan = planFor(folderId, "sort_by_type");
    const snap = snapshots[folderId] ?? snapshots.downloads;
    return suggestionList
      .filter((s) => s.id !== "rename_screenshots")
      .map((s) => {
        if (s.id === "sort_by_type") return { ...s, detail: `${plan.moves.toLocaleString()} files into ${plan.newFolders} folders` };
        if (s.id === "group_by_month") return { ...s, detail: `Folders for ${snap.oldest.split(" ")[1]} to 2026` };
        return s;
      });
  },
  async previewSuggestion(folderId, kind) {
    await wait(300);
    return planFor(folderId, kind);
  },
  async previewRequest(folderId, request) {
    await wait(800);
    const text = request.toLowerCase();
    if (text.includes("rename") || text.includes("screenshot")) return planFor(folderId, "rename_screenshots");
    if (text.includes("month") || text.includes("date")) return planFor(folderId, "group_by_month");
    if (text.includes("old") || text.includes("earliest")) return planFor(folderId, "oldest_files");
    if (text.includes("large") || text.includes("big") || text.includes("space")) return planFor(folderId, "largest_files");
    if (text.includes("type") || text.includes("sort")) return planFor(folderId, "sort_by_type");
    throw new Error("Tidy couldn't turn that into a plan. Try one of the suggestions, or say which files and what to do with them.");
  },
  async applyPlan(planId) {
    await wait(900);
    const [folderId, kind] = planId.split(":") as [string, SuggestionId];
    const plan = planFor(folderId, kind);
    const skipped = plan.moves > 100 ? 4 : 0;
    const runId = `run-${++runCounter}`;
    history = [
      {
        id: runId,
        title: plan.moves === 0 ? `Found the largest files in ${plan.folderName}` : plan.title.replace(/^Sort/, "Sorted").replace(/^Group/, "Grouped").replace(/^Rename/, "Renamed"),
        kind,
        when: timeNow(),
        day: "today",
        folderName: plan.folderName,
        summary: plan.moves === 0 ? "read only" : `${(plan.moves - skipped).toLocaleString()} moves${skipped ? `, ${skipped} skipped` : ""}`,
        status: plan.moves === 0 ? "read_only" : "done",
        steps:
          plan.moves === 0
            ? []
            : [
                { op: "create folder", detail: `${plan.groups[0]?.folder ?? "Images"}/` },
                { op: "move", detail: "IMG_2041.jpg → Images/IMG_2041.jpg" },
                { op: "move", detail: "invoice-0423.pdf → PDFs/invoice-0423.pdf" },
                { op: "move", detail: "invoice.pdf → PDFs/invoice (2).pdf" },
              ],
        totalSteps: plan.moves - skipped + plan.newFolders,
      },
      ...history,
    ];
    return { runId, moved: plan.moves - skipped, newFolders: plan.newFolders, skippedInUse: skipped, folderName: plan.folderName };
  },
  async undoRun(runId) {
    await wait(700);
    history = history.map((r) => (r.id === runId ? { ...r, status: "undone", undoneOn: timeNow() } : r));
  },
  async history() {
    return history;
  },

  async settings() {
    return settings;
  },
  async removeFolder(path) {
    settings = { ...settings, folders: settings.folders.filter((f) => f.path !== path) };
    return settings;
  },
  async setCrashReports(on) {
    settings = { ...settings, crashReports: on };
    return settings;
  },
  async clearHistory() {
    history = [];
    settings = { ...settings, historyBytes: 0 };
    return settings;
  },
};
