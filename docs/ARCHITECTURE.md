# Architecture

TidyAI has three parts that run on the user's machine:

```
┌───────────────────────────┐   invoke()    ┌───────────────────────────────┐   HTTP (localhost)  ┌──────────────────┐
│  UI (React + TypeScript)  │ ────────────▶ │  Rust core (Tauri)            │ ──────────────────▶ │  llama-server    │
│  chat · plan preview ·    │ ◀──────────── │  agent · policy · executor ·  │ ◀────────────────── │  (llama.cpp)     │
│  history / undo           │   events      │  journal · tools              │   JSON plan         │  Qwen3 4B GGUF   │
└───────────────────────────┘               └───────────────────────────────┘                     └──────────────────┘
```

## The request loop

1. **Ask.** The user types a request in the UI.
2. **Gather context.** `scan` looks through the chosen folder and all its subfolders (names, sizes, dates, types). File *contents* are not sent to the model unless a tool needs them.
3. **Plan.** `llm` sends the request and context to the local llama-server and asks for a JSON plan that matches a fixed schema (grammar-constrained output).
4. **Validate.** `policy` checks every step: the path is inside an allowed folder, it isn't a system location, there's no delete, and the step count is within limits. Invalid plans are rejected and the model may retry.
5. **Preview.** `agent` expands the plan into concrete operations (e.g. *move `a.pdf` → `Documents/a.pdf`*) and the UI shows them.
6. **Approve.** Nothing happens until the user approves.
7. **Execute and journal.** `executor` checks each operation against `policy` again, then runs it, and `journal` records it first, so the whole run can be undone. `run_changes` reads the journal back, so the window lists each file before and after. Every apply, save and undo goes through `filesChanged` in `src/lib/service.ts`, which makes screens that stay open list their files again.
8. **Clean up folders.** Folders that the run left without files move to `_tidyAI_backup`, as `SetFolderAside` steps in the same journal. Undo brings them back, then removes the folders the run made and the backup folder, if they are empty. Folders with a `desktop.ini`, the system's own folders and other folders added to TidyAI stay where they are. Scans and reports skip the backup folder.

## Recommendations

When a folder is opened, nobody has asked for anything yet, so TidyAI works out what would help:

1. `scan` walks the whole tree. For a folder with 5,000 files or more, or one that takes over a second, `saved` keeps the result until the user presses Rescan or TidyAI changes files there. Files of apps, code projects and saved web pages are marked as fixed: counted, but never part of a plan.
2. `skills::suggestions` lists every skill that would do something there, from the types of files found. To add one, add a `Skill`, an entry in this function and a line in `llm/prompts.rs`.
3. `advice::rank` orders the list with fixed rules. The UI shows this at once, and it is all there is without a model.
4. `advice::facts` describes the folder in about 300 words: counts, folder names and a few file names, never contents. `ADVISOR_PROMPT` holds the filing rules, and the model answers with one to three skill names and a reason for each.
5. `advice::apply` checks the answer. Unknown skills, two ways of sorting the same files, and texts with wrong numbers are dropped.

Taking files out of subfolders is only recommended when most of them have names such as "New folder" or "misc". To measure a prompt change, run the `recommend` example against a few folders.

## Modules (`src-tauri/src/`)

| Module | Responsibility |
|---|---|
| `agent` | Plan and step types, and the request → plan → preview loop |
| `scan` | Walks a folder and its subfolders, and marks what must stay whole |
| `saved` | Keeps the scan of a large folder, the model's advice and video details on disk, so the folder opens at once next time. Plans never use it: they start with a new scan |
| `files` | The Files view: sorts and groups the files of a scan, and applies the same order to plans |
| `recent` | When files were last opened, from the list the system keeps (Recent shortcuts on Windows, Spotlight on macOS, `recently-used.xbel` on Linux) |
| `skills` | The built-in actions: what each would do, and the plan for it |
| `advice` | Ranks the actions for a folder and checks what the model recommends |
| `llm` | Starts and talks to the llama-server sidecar; holds the prompts |
| `policy` | Allowed roots, blocked paths, limits. The single gate every step passes through |
| `executor` | Applies approved operations, handling name conflicts and cross-drive moves |
| `empty` | Finds folders without files, and moves, restores or removes them |
| `journal` | Append-only log of operations, used for undo |
| `tools` | Built-in capabilities: organize, rename, find duplicates and large files, summarize |
| `pictures` | The Images screen: listing and thumbnails, edits (`edit`), plans (`plan`), the vision model (`vision`) and the separate process that decodes pictures (`worker`) |
| `videos` | The Videos screen: what a file's headers say (`facts`), kinds of videos and film names (`kinds`), the built-in film list (`films`), suggestions (`list`), copies without private details (`strip`) |

## Pictures

- Pictures are decoded in a separate process (`tidy --picture-worker`), so a broken file can't close the app.
- Edits never change the original. `SaveCopy`, `SavePdf` and `SaveText` steps write new files, never over an existing one, and undo moves them to the Recycle Bin or Trash.
- The vision model is Qwen3.5 2B with its image projector (`models::EYES`). Only one llama-server runs at a time: `ai.rs` switches between the text model and the vision model.
- Memories: `pictures/faces.rs` finds faces with YuNet (`src-tauri/faces/`, run by `rten` in the worker process) and `pictures/moments.rs` picks the photos. The window draws collages and video frames on a canvas (`src/lib/memories.ts`), with the same code for the preview and the file. Videos are encoded by the web view (WebCodecs, through `mediabunny`): H.264 on Windows and macOS, WebM on Linux. `made.rs` saves the file as a run that can be undone.
- The Memories screen: `album.rs` keeps moments and what was made from them in `album.json`, as paths and choices. The window tells it which files a run moved, so a memory follows its photos.
- Music: `scripts/music.py` writes the tunes in `src/assets/music` and plays them with a free SoundFont. Run it only to change a tune.
- The model describes a picture; Rust turns that into safe names and folders. Descriptions are kept in `pictures.json` by file fingerprint, without names or paths.

## Videos

- Rust reads only the headers of MP4, MOV, MKV, WebM and AVI files, so a folder of large films lists quickly. The kind of a video comes from its name, length and headers.
- The app window plays, previews and converts videos with its own codecs (WebCodecs and the `mediabunny` package). No ffmpeg is shipped, so what can be converted depends on the system. AVI and WMV files are listed and sorted, but have no preview.
- Converted copies are new files saved through the `SaveMade` step. The original never changes.
- For a description, the vision model looks at one picture made of four stills. Descriptions are kept in `videos.json` by file fingerprint, without names or paths.
- Genres and years of films come from `videos/films.tsv.gz`, a list made from Wikidata (CC0) by `scripts/film-list.py`. Nothing is looked up online. Run the script before a release to add new films.

## Model runtime

- llama.cpp's `llama-server` ships with the app, with the libraries it needs, (`src-tauri/engine/llama-server`).
- Builds: **Metal** on macOS, **Vulkan** on Windows and Linux, with a CPU fallback.
- Default model: **Qwen3 4B Instruct, Q4_K_M** (~2.5 GB), downloaded on first run into the app data folder.
- The server listens on `127.0.0.1` only, on a random free port, and needs a key that changes on every start.
- Model downloads are pinned to one revision and SHA-256 in `models.rs`.

## Key decisions

- **Rust core** for safety-critical file logic and small installers.
- **The model never acts directly.** It only fills in a schema; the Rust code decides what is allowed.
- **No permanent deletes.** Duplicates and clutter are moved to a holding folder or the OS trash.
