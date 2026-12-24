<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/tidy-logo-dark.png">
    <img src="assets/logo/tidy-logo.png" alt="TidyAI" width="520">
  </picture>
</p>

<p align="center">
  <b>A local-first agent harness that lets a small AI model organize your files, without letting it touch them directly.</b><br>
  The model proposes. Rust checks. You approve. No cloud, no account, no cost.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: Apache 2.0" src="https://img.shields.io/badge/license-Apache%202.0-0F766E"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-14B8A6">
  <img alt="Status" src="https://img.shields.io/badge/status-early%20development-FCD34D">
  <a href="https://github.com/umair13adil/tidyai/actions"><img alt="CI" src="https://github.com/umair13adil/tidyai/actions/workflows/ci.yml/badge.svg"></a>
</p>

---

> [!NOTE]
> TidyAI is in early development. The app runs end to end (find or download a model, scan a folder, preview, apply, undo, history), but there are no signed installers yet. See [Status](#status).

## What is TidyAI?

TidyAI is two things in one repo:

- **A desktop assistant** that organizes your files from plain-language requests.
- **An agent harness** written in Rust: the code around the model that limits what it can propose, checks every step and makes the result reversible.

You can ask for things like:

> "Sort my Downloads folder by file type"
> "Rename my scans by what is in them"
> "Find duplicate files"
> "Show me photos with a dog"
> "Show me the biggest files I haven't opened in a year"

The model runs locally through [llama.cpp](https://github.com/ggml-org/llama.cpp), so your files and requests stay on your machine. The target is an ordinary laptop with **8 GB of RAM** and integrated graphics.

## How it works

These screenshots are from the running app on Linux, using a demo Downloads folder.

### 1. Use a model you already have, or download one

On first launch TidyAI looks for GGUF models that are already on your computer: the llama.cpp cache (where `llama-server -hf` saves them), the Hugging Face cache, LM Studio, Ollama, Jan and GPT4All. If there is none, it searches your user folder and, on Windows, the built-in drives. The best one it finds is selected, and you can pick another or download the recommended model instead. Nothing is downloaded without asking.

<p align="center"><img src="docs/screenshots/welcome-found-model.png" alt="Welcome screen: TidyAI found Qwen3 4B in the llama.cpp cache and offers Use this model or Download instead" width="820"></p>

### 2. Pick one folder

TidyAI only works in the folders you give it. Start with one and add more later in Settings.

<p align="center"><img src="docs/screenshots/pick-folder.png" alt="Pick a folder: Downloads, Desktop or Documents, or choose another" width="820"></p>

### 3. See what is in it, and get suggestions

TidyAI looks through the folder and all its subfolders and lists the actions that fit the types of files it finds: photos by month, documents renamed by content, installers and duplicates set aside, and so on. That works at once, without the AI model. The model on your computer then reads the counts and some file and folder names, picks the one to three actions that help most and says why. You can click any action or type a request in Ask TidyAI.

Apps, code projects and saved web pages inside the folder are counted but never taken apart. Files in subfolders you named yourself stay there unless you choose an action that says otherwise.

<p align="center"><img src="docs/screenshots/folder-snapshot.png" alt="Folder snapshot: 382 files in 8 subfolders, a breakdown by type and the next steps the AI model recommends, each with a reason" width="820"></p>

The Files tab lists every file in the folder and its subfolders. Choose what comes first: newest, oldest, recently opened, least used, largest, or by type. Show it as a list, with details, as a grid or in sections. TidyAI reads documents and lists changes in the same order.

<p align="center"><img src="docs/screenshots/files.png" alt="Files tab: a folder grouped by type, with pictures shown as thumbnails" width="820"></p>

### 4. Preview every change before anything happens

Each plan is shown in full before it runs. Untick any file you want to leave alone. When names clash, TidyAI adds a number or skips the file, whichever you choose. It never overwrites and nothing is ever deleted.

<p align="center"><img src="docs/screenshots/preview.png" alt="Preview: move 25 files into 7 new folders, before and after" width="820"></p>

### 5. Apply, and undo if you change your mind

<p align="center"><img src="docs/screenshots/done.png" alt="Done: moved 25 files into 7 folders, with an Undo all changes button" width="820"></p>

### 6. History keeps every step

Every request and run is saved on your computer: what you asked, which action the model picked, the plan, your approval and each file step. Any run can be undone from here.

After a run, and in History, every changed file is listed with its name and folder before and after, and a button that shows it in File Explorer or Finder.

<p align="center"><img src="docs/screenshots/history.png" alt="History: a rename run expanded to show its trace and each rename step, plus an undone sort and a read-only search" width="820"></p>

### 7. Report on any folder, and share it

Reports looks through any folder and its subfolders and shows what takes up the space, how old the files are, the largest files and how much identical copies use. It only reads, and it works without the AI model. Save the result as one web page that opens in any browser, or copy a short summary for a chat. File and folder names are left out unless you turn them on, and the folder's full path is never included.

<p align="center"><img src="docs/screenshots/report.png" alt="Folder report: 646 files, 10.5 GB, the main findings and a breakdown by type, with a Save to share button" width="820"></p>

### 8. Images

Images works on a folder of pictures. A small vision model on your computer can rename pictures by what they show, sort them by subject, find them by description, describe them or copy the text in them. Other tools need no AI model: sort by month, find look-alikes and blurry photos, resize, convert (also from iPhone HEIC on Windows and macOS), remove the location and camera details, turn, crop, and put pictures in one PDF. Edits are saved as copies, and your originals stay as they are.

<p align="center"><img src="docs/screenshots/images.png" alt="Images: a folder of photos with buttons to rename, sort, describe and copy text" width="820"></p>

**Memories** appears in Images when a folder has photos of people. It looks for moments worth sharing, such as a trip, a special day or this week in past years. You can turn a moment, or up to 20 photos you select, into a collage, a framed photo or an animated video. There are four styles (classic, instant photos, film strip, scrapbook), shapes for WhatsApp Status, posts and wide screens, vintage colors, and room for a title and your own music. On Windows and macOS videos are MP4 files under 16 MB. Everything is made on your computer, only when you ask.

<p align="center"><img src="docs/screenshots/memories.png" alt="Memories: a preview of an animated collage next to choices for style, shape, colors and title" width="820"></p>

### 9. Videos

Videos works out what is in a folder: phone and camera clips, videos from chats, screen recordings, meetings, TV shows, films or lessons. It reads names and the details inside each file, so this is quick and needs no AI model. It then suggests what fits, such as sorting phone clips by month or episodes by show and season.

A folder of films opens in film mode: sort by genre, release year or decade, and turn `The.Long.Night.2021.1080p.x264.mkv` into `The Long Night (2021).mkv`. Subtitles move along. Years and genres come from a list of films inside TidyAI, made from [Wikidata](https://www.wikidata.org), so no film name goes online.

The vision model can name, sort, describe and find videos by a few stills from each. TidyAI can also save smaller, Full HD, MP4 or silent copies, only the sound, or a copy without the location and camera details. It uses the video support of your system: AVI and WMV files are listed but can't be opened, and iPhone HEVC videos need the HEVC extension on some Windows PCs.

### 10. Settings

Change the model, import a `.gguf` file, manage folders and clear history.

<p align="center"><img src="docs/screenshots/settings.png" alt="Settings: allowed folders, privacy, AI model details and history" width="820"></p>

## Why a harness?

Small local models make mistakes, and an agent with shell access can turn one mistake into lost files. TidyAI's design assumes the model will sometimes be wrong and puts the safety in ordinary, testable code instead of in the prompt.

```
request ─▶ local model ─▶ plan (JSON) ─▶ policy check ─▶ preview ─▶ you approve ─▶ journal ─▶ execute
                                                                                      │
                                                                                      └─▶ undo
```

- **The model picks, Rust plans.** The model's reply is held to a JSON schema that can only name one of TidyAI's built-in actions (sort by type, group by month, photos by month, rename screenshots, rename documents by content, find duplicates, set installers aside, largest or oldest files). Rust code then builds the plan, which can only use three operations: `create_folder`, `move` and `rename`. There is no delete and no shell.
- **One policy gate.** Every step is checked against the folders you allowed, with symlinks resolved, and again just before it runs.
- **Human approval.** Nothing runs until you've seen the full list of changes.
- **Journal first.** Each operation is written to disk before it runs, so a run can be undone, even after a crash.
- **No overwrites.** The executor refuses to replace an existing file.

A plan looks like this:

```json
{
  "summary": "Group PDFs into one folder",
  "steps": [
    { "op": "create_folder", "path": "/home/u/Downloads/PDFs" },
    { "op": "move", "from": "/home/u/Downloads/a.pdf", "to": "/home/u/Downloads/PDFs/a.pdf" }
  ]
}
```

## Status

| Part | Today | Still to do |
|---|---|---|
| Model setup | ✅ Finds existing GGUF models (from other AI apps or anywhere on the drives), resumable download with SHA-256 check, picks a smaller model under 8 GB, checks memory and graphics card, keeps several models | |
| Local model (`llm`, `advice`) | ✅ Starts llama-server, recommends what a folder needs, routes typed requests, all with schema-constrained output | Multi-step requests |
| Skills (`skills`) | ✅ Work on all subfolders. Sort by type, group by month, photos by month, set installers aside, rename screenshots, rename documents by content, move duplicates aside, largest and oldest files | Bulk rename by pattern |
| Safety rules (`policy`) | ✅ Allowed folders with symlinks resolved, system folders and `..` blocked, name checks, step limit, checked at preview and again at apply | |
| Execution (`executor`) | ✅ Create, move and rename without overwriting | Moves across drives |
| History and undo (`history`, `journal`) | ✅ Saved to disk per run with the request, model choice, plan and each step; undo from History, also after a crash or after the folder was removed from TidyAI | Remove empty folders on undo |
| Folder reports (`report`) | ✅ Statistics for any folder, saved as a self-contained page, names hidden by default | PDF export |
| Desktop UI | ✅ Welcome, folder picker, snapshot, preview, done, reports, history, settings, dark theme, drop a folder on the window | |
| Windows | ✅ Installer and Microsoft Store package, both with "Open in TidyAI" in File Explorer | Signed installer |

## Download

Prebuilt installers will be published on the [Releases](https://github.com/umair13adil/tidyai/releases) page once the first version is ready.

| Planned platform | Installer | GPU acceleration |
|---|---|---|
| Windows 10/11 | `.msi` / `.exe` | Vulkan (most integrated and dedicated GPUs) |
| macOS 12+ (Apple Silicon & Intel) | `.dmg` | Metal |
| Linux | `.AppImage` / `.deb` | Vulkan or CPU |

On first launch TidyAI uses a model already on your computer if it finds one. Otherwise it checks your memory, processor, graphics card and free space, and recommends one of three models: Qwen3.5 2B (1.3 GB), **Qwen3 4B** (2.5 GB) or Qwen3 8B (5 GB). You can keep several and switch in Settings. After that it works fully offline.

## Build from source

### Prerequisites

- [Rust](https://rustup.rs) (stable)
- [Node.js](https://nodejs.org) LTS and [pnpm](https://pnpm.io)
- The [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS
  (Xcode Command Line Tools on macOS, Visual Studio C++ Build Tools and WebView2 on Windows, `webkit2gtk` on Linux)

### Run in development

```bash
git clone https://github.com/umair13adil/tidyai.git
cd tidyai
pnpm install

# Download the llama.cpp server binary for your platform into src-tauri/engine/
# (Intel Macs: no prebuilt binary is available, build llama.cpp from source)
./scripts/fetch-llama-server.sh        # macOS (Apple Silicon) / Linux
# .\scripts\fetch-llama-server.ps1     # Windows (PowerShell)

pnpm tauri dev
```

### Build an installer

```bash
# Fetch llama-server first (above): it ships inside the installer.
pnpm run bundle
```

Installers are written to `src-tauri/target/release/bundle/`.

## Project structure

```
tidy/
├── src/                    # Desktop UI (React + TypeScript, rendered by Tauri)
│   ├── components/         # UI components: chat, plan preview, history
│   └── lib/                # Typed wrappers around Tauri commands
├── src-tauri/              # Rust core
│   ├── src/
│   │   ├── agent/          # Plan types and the request → plan → preview loop
│   │   ├── llm/            # Client for the local llama-server sidecar + prompts
│   │   ├── policy/         # Safety rules: allowed folders, blocked paths, limits
│   │   ├── executor/       # Applies an approved plan step by step
│   │   ├── journal/        # Records every action so it can be undone
│   │   ├── report/         # Read-only folder statistics and the shareable page
│   │   ├── tools/          # Built-in tools: organize, rename, duplicates, summary
│   │   ├── lib.rs          # Tauri app setup and commands
│   │   └── main.rs         # Entry point
│   ├── engine/             # llama-server and its libraries (downloaded, not committed)
│   ├── capabilities/       # Tauri permission files
│   ├── icons/              # App icons (generated from assets/logo)
│   └── tauri.conf.json
├── assets/logo/            # Logo, wordmark and social preview (SVG + PNG)
├── docs/                   # Architecture, roadmap and setup guides
├── models/                 # Local model cache for development (not committed)
├── scripts/                # Helper scripts (fetch llama-server, etc.)
└── .github/                # CI workflow, issue and PR templates
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how the pieces fit together.

## Roadmap

- [x] v0.1: Organize a folder with preview and undo (macOS + Windows)
- [x] v0.2: Rename documents by content, folder report
- [x] v0.3: Duplicate and large-file finder
- [ ] Linux packages
- [x] v0.4: Model picker (smaller models for 4 GB machines, larger for 16 GB+)
- [ ] Signed installers and auto-update

Full details in [docs/ROADMAP.md](docs/ROADMAP.md).

## Contributing

Contributions are welcome, whether that's code, testing on different hardware, translations or ideas. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md) first.

Good places to start are issues labelled [`good first issue`](https://github.com/umair13adil/tidyai/labels/good%20first%20issue).

## Security

TidyAI works directly with your files, so safety matters. If you find a security issue, please follow [SECURITY.md](SECURITY.md) instead of opening a public issue.

## Acknowledgements

- [llama.cpp](https://github.com/ggml-org/llama.cpp) for fast local inference
- [Tauri](https://tauri.app) for the lightweight cross-platform shell
- [Qwen](https://huggingface.co/Qwen) for the open model weights

## License

TidyAI is licensed under the [Apache License 2.0](LICENSE). Model weights are downloaded separately and are covered by their own licenses.
