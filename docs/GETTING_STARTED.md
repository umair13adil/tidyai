# Getting started

This guide takes you from a fresh clone to a running development build.

## 1. Install the prerequisites

- [Rust](https://rustup.rs) (stable)
- [Node.js](https://nodejs.org) LTS and [pnpm](https://pnpm.io)
- The [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS

## 2. Run the app

```bash
git clone https://github.com/umair13adil/tidyai.git
cd tidyai
pnpm install
pnpm tauri dev
```

The first run compiles every Rust dependency, so it is slower than later ones.
For now you'll see Tauri's starter screen: Tidy's own UI hasn't been built yet.

## 3. Run the checks

These are the checks CI runs on Windows, macOS and Linux:

```bash
pnpm build      # Tauri embeds dist/, so build the UI first
cargo fmt    --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test   --manifest-path src-tauri/Cargo.toml
```

## 4. Fetch llama-server (only for work on the `llm` module)

```bash
./scripts/fetch-llama-server.sh          # macOS (Apple Silicon) / Linux
.\scripts\fetch-llama-server.ps1         # Windows
```

This installs a pinned, checksum-verified build into `src-tauri/binaries/`. The app doesn't start it yet.
Intel Macs have no prebuilt binary, so build [llama.cpp](https://github.com/ggml-org/llama.cpp) from source.

## Working on the UI without the Rust core

The screens can run in a normal browser with mock data, which is faster for UI work:

```bash
pnpm dev        # then open http://localhost:1420
```

The mock lives in `src/lib/mock.ts`. It walks the whole first-run flow (welcome, pick a folder, snapshot, preview, apply, undo) and simulates the model download in about 40 seconds. Add `?model=failed`, `?model=disk` or `?model=basic` to the URL to see the other AI model states. Nothing in the mock touches your files.

The screens only talk to Tidy through the `TidyService` interface in `src/lib/service.ts`. As each Rust command lands, replace the matching mock method with an `invoke()` call in `src/lib/api.ts`.

## Where to go next

- [ARCHITECTURE.md](ARCHITECTURE.md): how the pieces fit together
- [ROADMAP.md](ROADMAP.md): what's planned
- [CONTRIBUTING.md](../CONTRIBUTING.md): how to submit changes, and the safety rules they must follow

## Changing the app icon

Edit the files in `assets/logo/`, then regenerate every size:

```bash
pnpm tauri icon assets/logo/tidy-icon-1024.png
```
