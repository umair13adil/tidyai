<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/tidy-logo-dark.png">
    <img src="assets/logo/tidy-logo.png" alt="Tidy" width="520">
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
> Tidy is in early development and there is no usable app yet. The core safety modules exist; the model connection, approval flow and UI are still being built. See [Status](#status).

## What is Tidy?

Tidy is two things in one repo:

- **A desktop assistant** that will organize your files from plain-language requests.
- **An agent harness** written in Rust: the code around the model that limits what it can propose, checks every step and makes the result reversible.

You'll be able to ask for things like:

> "Sort my Downloads folder by file type"
> "Rename these holiday photos by the date they were taken"
> "Show me the biggest files I haven't opened in a year"

The model runs locally through [llama.cpp](https://github.com/ggml-org/llama.cpp), so your files and requests stay on your machine. The target is an ordinary laptop with **8 GB of RAM** and integrated graphics.

## Why a harness?

Small local models make mistakes, and an agent with shell access can turn one mistake into lost files. Tidy's design assumes the model will sometimes be wrong and puts the safety in ordinary, testable code instead of in the prompt.

```
request ─▶ local model ─▶ plan (JSON) ─▶ policy check ─▶ preview ─▶ you approve ─▶ journal ─▶ execute
                                                                                      │
                                                                                      └─▶ undo
```

- **Typed plans, not tool calls.** The model can only describe three operations: `create_folder`, `move` and `rename`. There is no delete and no shell, so a plan containing either fails to parse.
- **One policy gate.** Every step is checked against the folders you allowed, with symlinks resolved, and again just before it runs.
- **Human approval.** Nothing runs until you've seen the full list of changes.
- **Journal first.** Each operation is recorded before it runs, so a run can be undone.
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
| Plan format (`agent`) | ✅ Typed steps, unknown operations rejected | Request → plan → preview loop |
| Safety rules (`policy`) | ✅ Allowed folders with symlinks resolved, `..` blocking, name checks, step limit | Block system folders |
| Execution (`executor`) | ✅ Create, move and rename without overwriting, policy re-checked before each step | Moves across drives |
| Undo (`journal`) | ✅ In-memory record and undo steps | Save to disk, connect to the executor |
| Tools (`tools`) | ✅ Folder summary | Organize, bulk rename, duplicates, large files |
| Local model (`llm`) | System prompt and config only | Start llama-server, request plans |
| Desktop UI | Typed command wrappers only | Chat, preview, history |

## Download

Prebuilt installers will be published on the [Releases](https://github.com/umair13adil/tidyai/releases) page once the first version is ready.

| Planned platform | Installer | GPU acceleration |
|---|---|---|
| Windows 10/11 | `.msi` / `.exe` | Vulkan (most integrated and dedicated GPUs) |
| macOS 12+ (Apple Silicon & Intel) | `.dmg` | Metal |
| Linux | `.AppImage` / `.deb` | Vulkan or CPU |

On first launch Tidy will download its default model (**Qwen3 4B, Q4_K_M**, about 2.5 GB) once. After that it will work fully offline.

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

# Download the llama.cpp server binary for your platform into src-tauri/binaries/
# (Intel Macs: no prebuilt binary is available, build llama.cpp from source)
./scripts/fetch-llama-server.sh        # macOS (Apple Silicon) / Linux
# .\scripts\fetch-llama-server.ps1     # Windows (PowerShell)

pnpm tauri dev
```

### Build an installer

```bash
pnpm tauri build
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
│   │   ├── tools/          # Built-in tools: organize, rename, duplicates, summary
│   │   ├── lib.rs          # Tauri app setup and commands
│   │   └── main.rs         # Entry point
│   ├── binaries/           # llama-server sidecar (downloaded, not committed)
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

- [ ] v0.1: Organize a folder with preview and undo (macOS + Windows)
- [ ] v0.2: Bulk rename and folder summary
- [ ] v0.3: Duplicate and large-file finder, Linux packages
- [ ] v0.4: Model picker (smaller models for 4 GB machines, larger for 16 GB+)
- [ ] Signed installers and auto-update

Full details in [docs/ROADMAP.md](docs/ROADMAP.md).

## Contributing

Contributions are welcome, whether that's code, testing on different hardware, translations or ideas. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md) first.

Good places to start are issues labelled [`good first issue`](https://github.com/umair13adil/tidyai/labels/good%20first%20issue).

## Security

Tidy works directly with your files, so safety matters. If you find a security issue, please follow [SECURITY.md](SECURITY.md) instead of opening a public issue.

## Acknowledgements

- [llama.cpp](https://github.com/ggml-org/llama.cpp) for fast local inference
- [Tauri](https://tauri.app) for the lightweight cross-platform shell
- [Qwen](https://huggingface.co/Qwen) for the open model weights

## License

Tidy is licensed under the [Apache License 2.0](LICENSE). Model weights are downloaded separately and are covered by their own licenses.
