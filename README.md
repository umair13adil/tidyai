<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/tidy-logo-dark.png">
    <img src="assets/logo/tidy-logo.png" alt="TidyAI" width="520">
  </picture>
</p>

<p align="center">
  <b>Sort, rename, find and edit your files, photos and videos with AI that runs on your own computer.</b><br>
  You see every change before it happens and can undo it later. No cloud, no account, no cost.
</p>

<p align="center">
  <a href="https://apps.microsoft.com/store/detail/9N3MSSG04DLT?cid=DevShareMCLPCS"><img src="https://get.microsoft.com/images/en-us%20dark.svg" alt="Get TidyAI from the Microsoft Store" width="200"></a>
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: Apache 2.0" src="https://img.shields.io/badge/license-Apache%202.0-0F766E"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-14B8A6">
  <img alt="Status" src="https://img.shields.io/badge/status-early%20development-FCD34D">
  <a href="https://github.com/umair13adil/tidyai/actions"><img alt="CI" src="https://github.com/umair13adil/tidyai/actions/workflows/ci.yml/badge.svg"></a>
</p>

---

<p align="center"><img src="docs/store/screenshot-1-overview.png" alt="A Downloads folder in TidyAI: 33 files by type, and recommended next steps such as finding duplicates and setting installers aside" width="820"></p>

> [!NOTE]
> TidyAI is in early development. This page describes version 1.5.1, and the Microsoft Store can be a version behind. On Windows, [get it from the Microsoft Store](https://apps.microsoft.com/store/detail/9N3MSSG04DLT?cid=DevShareMCLPCS). On macOS and Linux, [build it from source](#build-from-source) for now. See [Status](#status).

## What TidyAI does

| | What you can do |
|---|---|
| **[Folders](#folders)** | See what is in a folder and its subfolders, get recommendations, sort by type or month, rename documents by content, set duplicates and installers aside |
| **[Files](#files)** | Browse everything newest, oldest, recently opened, least used, largest or by type first |
| **[Images](#images)** | Rename photos by what they show, sort by subject, find by description, copy text, find look-alikes and blurry shots, edit copies |
| **[Memories](#memories)** | Turn photos into collages, framed photos and animated videos with music, and open them again later |
| **[Videos](#videos)** | Tell phone clips, TV shows and films apart, sort films by genre or year, clean up names, make smaller copies |
| **[Reports](#reports)** | See what takes up space in any folder, and share the result as one web page |
| **[Changes and History](#preview-apply-undo)** | Check every change first, see what changed afterwards, set emptied folders aside, and undo a whole run |

You can click a suggestion or ask in plain words:

> "Sort my Downloads folder by file type"
> "Rename my scans by what is in them"
> "Find duplicate files"
> "Show me photos with a dog"

The AI models run locally through [llama.cpp](https://github.com/ggml-org/llama.cpp), so your files and requests stay on your machine. The target is an ordinary laptop with **8 GB of RAM** and integrated graphics. Many tools need no AI model at all.

## A tour of the app

### First start

TidyAI looks for GGUF models already on your computer: the llama.cpp and Hugging Face caches, LM Studio, Ollama, Jan and GPT4All. If there is none, it searches your user folder and, on Windows, the built-in drives. The best one it finds is selected, and you can pick another or download the recommended one. Nothing is downloaded without asking.

Then you pick a folder. TidyAI only works in the folders you give it, and you can add more at any time.

### Folders

TidyAI looks through the folder and all its subfolders and lists the actions that fit what it finds. This works at once, without a model. The model on your computer then reads the counts and some file and folder names, picks the one to three actions that help most and says why.

- Sort by type, group by month, or sort photos by month
- Rename screenshots by date, and documents by what is written in them (scans on Windows only)
- Move identical copies and installers to a folder to review
- List the largest and oldest files

Apps, code projects and saved web pages are counted but never taken apart. Files in subfolders you named yourself stay there unless you choose an action that says otherwise.

TidyAI remembers what it found in a large folder, so the folder opens at once the next time. The top of the screen says when it was scanned. Press **Rescan** or <kbd>F5</kbd> after other apps added or removed files. Changes made by TidyAI are always picked up, and every preview starts with a new scan.

TidyAI can remember the tasks you repeat and how you like files to be named. This stays on your computer, and you can turn it off or clear it in Settings.

<p align="center"><img src="docs/store/screenshot-9-duplicates.png" alt="Preview of moving five duplicate files to one folder to review, each listed under the file that is kept" width="820"></p>

### Files

The Files tab lists every file in the folder and its subfolders. Choose what comes first, and show it as a list, with details, as a grid or in sections. TidyAI reads documents and lists changes in the same order.

<p align="center"><img src="docs/store/screenshot-7-files.png" alt="Files tab: a grid of photos, newest first" width="820"></p>

### Images

A small vision model on your computer can rename pictures by what they show, sort them by subject, find them by description, describe them or copy the text in them.

<p align="center"><img src="docs/store/screenshot-3-rename-photos.png" alt="Preview of 19 photos renamed by what they show, such as DSC_0420.jpg to Cat in hollow log.jpg" width="820"></p>

Other tools need no model:

- **Organize:** sort by month taken, rename by date, find look-alikes and blurry photos
- **Edit copies:** resize, make smaller, convert to JPG or PNG (also from iPhone HEIC on Windows and macOS), improve light, black and white, turn, mirror, crop, remove the location and camera details, or put pictures in one PDF

Edits are saved as copies, and your originals stay as they are.

<p align="center"><img src="docs/store/screenshot-4-images.png" alt="Images: a folder of photos with a search box and AI tools to rename, sort, describe and copy text" width="820"></p>

### Memories

Memories appears in Images when a folder has photos of people. It looks for moments worth sharing, such as a trip, a special day or this week in past years. Turn a moment, or up to 20 photos you select, into a collage, a framed photo or an animated video.

There are four styles, shapes for WhatsApp Status, posts and wide screens, vintage colors, and room for a title. Pick one of six tunes that come with TidyAI, or your own music. Videos are MP4 files under 16 MB on Windows and macOS, and WebM files on Linux. TidyAI finds where faces are so a collage doesn't cut them off. It does not recognize who people are.

Every picture and video has a small “Created by TidyAI” in the bottom right corner.

TidyAI keeps the moments it found and what you made from them under **Memories** in the menu, so you can open or share another one later without searching again.

<p align="center"><img src="docs/store/screenshot-5-memories.png" alt="Memories: a scrapbook collage of six photos next to choices for style, shape, colors and title" width="820"></p>

### Videos

TidyAI works out what a folder holds: phone and camera clips, videos from chats, screen recordings, meetings, TV shows, films or lessons. It reads names and the details inside each file, so this is quick and needs no model. It then suggests what fits.

- **Films:** sort by genre, release year or decade, and turn `The.Long.Night.2021.1080p.x264.mkv` into `The Long Night (2021).mkv`. Subtitles move along. Years and genres come from a list inside TidyAI, made from [Wikidata](https://www.wikidata.org), so no film name goes online.
- **TV shows:** sort by show and season.
- **Other videos:** sort by kind or month, and find identical copies and very short clips.
- **With the vision model:** name, sort, describe and find videos by a few stills from each.
- **Edited copies:** smaller, Full HD, MP4, without sound, only the sound, or without the location and camera details.

Previews and copies use the video support of your system. AVI and WMV files are listed but can't be opened, and iPhone HEVC videos need the HEVC extension on some Windows PCs.

<p align="center"><img src="docs/store/screenshot-6-films.png" alt="Videos: a folder of ten films with their genres, and suggestions to sort by genre and clean up names" width="820"></p>

### Reports

Reports looks through any folder and shows what takes up the space, how old the files are, the largest files and how much identical copies use. It only reads, and it needs no model. Save the result as one web page that opens in any browser, or copy a short summary for a chat. File and folder names are left out unless you turn them on, and the folder's full path is never included.

<p align="center"><img src="docs/screenshots/report.png" alt="Folder report: 646 files, 10.5 GB, the main findings and a breakdown by type, with a Save to share button" width="820"></p>

### Preview, apply, undo

Each plan is shown in full before it runs. Untick any file you want to leave alone. When names clash, TidyAI adds a number or skips the file, whichever you choose. It never overwrites or deletes your files.

<p align="center"><img src="docs/store/screenshot-2-preview.png" alt="Preview of moving 33 files into 7 folders, with a checkbox for each file" width="820"></p>

After a run, every changed file is listed with its name and folder before and after, and a button that shows it in File Explorer or Finder. History keeps the same list for every run, with what you asked, what the model picked and each step. Any run can be undone from there. Folders that a run leaves empty move to `_tidyAI_backup` inside the folder you tidied. Undo brings them back and removes the empty folders the run made. Undoing an edited copy moves that copy to the Recycle Bin or Trash.

<p align="center"><img src="docs/store/screenshot-8-changes.png" alt="Renamed 19 pictures: old and new names side by side, with Undo all changes and Show in folder buttons" width="820"></p>

## Privacy

TidyAI has no account, no ads and no telemetry of its own. It goes online only to download a model, after you ask for it. See the [privacy policy](PRIVACY.md) for everything it reads and stores.

## How it stays safe

TidyAI is also an **agent harness** written in Rust: the code around the model that limits what it can propose, checks every step and makes the result reversible.

Small local models make mistakes, and an agent with shell access can turn one mistake into lost files. TidyAI's design assumes the model will sometimes be wrong and puts the safety in ordinary, testable code instead of in the prompt.

```
request ─▶ local model ─▶ plan (JSON) ─▶ policy check ─▶ preview ─▶ you approve ─▶ journal ─▶ execute
                                                                                      │
                                                                                      └─▶ undo
```

- **The model picks, Rust plans.** For a folder, the model's reply is held to a JSON schema that can only name TidyAI's built-in actions. For pictures and videos it only describes what it sees. Rust code turns that into a plan of folders to create, files to move or rename, and new copies to save. There is no step that deletes a file (undo removes folders the run made, only once they are empty), and the model has no shell.
- **One policy gate.** Every step is checked against the folders you allowed, with symlinks resolved, and again just before it runs.
- **Human approval.** Nothing runs until you've seen the full list of changes.
- **Journal first.** Each operation is written to disk before it runs, so a run can be undone, even after a crash.
- **No overwrites.** The executor refuses to replace an existing file.
- **Risky files stay apart.** Documents and pictures are read in a separate process, so a broken file can't close the app.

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

| Part | Works today | Still to do |
|---|---|---|
| Model setup | ✅ Finds existing GGUF models, resumable download with SHA-256 check, recommends a model for your memory and graphics card, keeps several | |
| Folders | ✅ Recommendations and built-in actions across all subfolders, typed requests | Requests with several steps, bulk rename by pattern, scans on macOS and Linux |
| Files | ✅ Six orders and four views | |
| Images | ✅ AI tools, organizing, edited copies, PDF | Background removal, HEIC on Linux |
| Memories | ✅ Collages, framed photos and videos in four styles, six built-in tunes, and a list of the moments found and made | |
| Videos | ✅ Film mode, TV shows, AI tools, edited copies | Previews of AVI and WMV |
| Reports | ✅ Saved as a self-contained page, names hidden by default | PDF export |
| Preview, history and undo | ✅ Saved to disk per run, undo also after a crash or after the folder was removed from TidyAI, emptied folders set aside and brought back | Moves across drives |
| Windows | ✅ On the Microsoft Store, with "Open in TidyAI" in File Explorer | Signed installer outside the Store |
| macOS and Linux | ✅ Built and tested in CI | Published packages |

## Download

**Windows:** TidyAI is free on the [Microsoft Store](https://apps.microsoft.com/store/detail/9N3MSSG04DLT?cid=DevShareMCLPCS). It needs Windows 10 (version 2004 or later) or Windows 11, on a 64-bit PC.

**macOS and Linux:** there are no packages yet, so [build it from source](#build-from-source). Packages will be on the [Releases](https://github.com/umair13adil/tidyai/releases) page.

| Platform | Package | GPU acceleration |
|---|---|---|
| Windows 10/11 | [Microsoft Store](https://apps.microsoft.com/store/detail/9N3MSSG04DLT?cid=DevShareMCLPCS) | Vulkan (most integrated and dedicated GPUs) |
| macOS (Apple Silicon) | `.dmg`, planned | Metal |
| Linux | `.AppImage` / `.deb`, planned | Vulkan or CPU |

### AI models

TidyAI uses a model you already have, or recommends one of these. You can keep several and switch in Settings. After the download it works offline.

| Model | Download | Suggested memory | Used for |
|---|---|---|---|
| Qwen3.5 2B | 1.3 GB | 4 GB | Requests and recommendations |
| **Qwen3 4B** | 2.5 GB | 8 GB | Requests and recommendations |
| Qwen3 8B | 5 GB | 16 GB | Requests and recommendations |
| Qwen3.5 2B with vision | up to 1.95 GB | 8 GB | The AI tools in Images and Videos |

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
tidyai/
├── src/                    # Desktop UI (React + TypeScript, rendered by Tauri)
│   ├── screens/            # Home, Images, Memories, Videos, Reports, History, Settings
│   ├── components/         # Shared UI: file browser, viewers, model picker, change list
│   └── lib/                # Typed wrappers around Tauri commands, collage and video making
├── src-tauri/              # Rust core
│   ├── src/
│   │   ├── agent/          # Plan and step types
│   │   ├── llm/            # Local llama-server sidecar and prompts
│   │   ├── policy/         # Safety rules: allowed folders, blocked paths, limits
│   │   ├── executor/       # Applies an approved plan step by step
│   │   ├── journal/        # Records every step so it can be undone
│   │   ├── pictures/       # Images: listing, edits, vision model, faces, moments
│   │   ├── videos/         # Videos: file details, kinds, film list, private details
│   │   ├── report/         # Read-only folder statistics and the shareable page
│   │   ├── tools/          # Facts gathered from disk for the model and the UI
│   │   ├── saved.rs        # Keeps scans of large folders, so they open at once
│   │   ├── empty.rs        # Folders that a run or an undo leaves empty
│   │   ├── scan.rs         # Walks a folder and its subfolders
│   │   ├── skills.rs       # The built-in folder actions
│   │   ├── advice.rs       # Recommendations, and checks on what the model says
│   │   └── album.rs        # The moments and memories kept in the menu
│   ├── engine/             # llama-server and its libraries (downloaded, not committed)
│   ├── faces/              # Small face-finding model for Memories
│   ├── explorer-menu/      # "Open in TidyAI" in File Explorer
│   └── msix/               # Microsoft Store package
├── assets/logo/            # Logo, wordmark and social preview (SVG + PNG)
├── docs/                   # Architecture, roadmap, setup guide and Store images
├── models/                 # Local model cache for development (not committed)
├── scripts/                # Fetch llama-server, build packages, film list
└── .github/                # CI workflows, issue and PR templates
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how the pieces fit together.

## Roadmap

- [x] Organize folders with preview and undo
- [x] Rename documents by content, find duplicates, folder reports
- [x] Model picker for 4 GB to 16 GB machines
- [x] Images, Memories and Videos
- [x] Microsoft Store release
- [ ] Linux packages
- [ ] Signed installers and auto-update
- [ ] Translations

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
- [Mediabunny](https://github.com/Vanilagy/mediabunny) for reading and converting videos
- [Wikidata](https://www.wikidata.org) for the film list
- [MuseScore_General](https://musescore.org) SoundFont for the instruments in the built-in tunes ([license](src/assets/music/LICENSE))
- [PD12M](https://huggingface.co/datasets/Spawning/PD12M) for the public domain photos in the screenshots

## License

TidyAI is licensed under the [Apache License 2.0](LICENSE). Model weights are downloaded separately and are covered by their own licenses.
