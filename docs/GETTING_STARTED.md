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

On first launch TidyAI looks for a GGUF model that is already on your computer, so you don't download one twice. It checks:

- the llama.cpp cache (`LLAMA_CACHE`, `~/Library/Caches/llama.cpp` on macOS, `%LOCALAPPDATA%\llama.cpp` on Windows, `~/.cache/llama.cpp`)
- the Hugging Face cache (`HF_HUB_CACHE`, `HF_HOME/hub` or `~/.cache/huggingface/hub`), which is where newer `llama-server -hf` builds save models
- LM Studio (`~/.lmstudio/models`, `~/.cache/lm-studio/models`, or the folder set in LM Studio)
- Ollama (`OLLAMA_MODELS` or `~/.ollama/models`)
- Jan, GPT4All and any other app with a `models` folder in its app data

If none of these has a model, it searches your user folder and the built-in drives (Windows) for up to 20 seconds. Not on macOS, where that would open permission questions.

The best model it finds is selected. You can pick another one or download the recommended model instead. You can also pick any `.gguf` file, and change the model later in Settings.

## 3. Run the checks

These are the checks CI runs on Windows, macOS and Linux:

```bash
pnpm build      # Tauri embeds dist/, so build the UI first
cargo fmt    --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test   --manifest-path src-tauri/Cargo.toml
```

## 4. Fetch llama-server (needed for typed requests)

```bash
./scripts/fetch-llama-server.sh          # macOS (Apple Silicon) / Linux
.\scripts\fetch-llama-server.ps1         # Windows
```

This installs a pinned, checksum-verified build into `src-tauri/engine/`. In development TidyAI starts it from there; it also finds `llama-server` on your `PATH` or in Homebrew's folders.
Intel Macs have no prebuilt binary, so build [llama.cpp](https://github.com/ggml-org/llama.cpp) from source.

## Where TidyAI keeps its data

Everything stays in the local app data folder (`%LOCALAPPDATA%\io.github.umair13adil.tidy\` on Windows, `~/Library/Application Support/io.github.umair13adil.tidy/` on macOS, `~/.local/share/io.github.umair13adil.tidy/` on Linux):

- `settings.json`: the folders TidyAI may use and the chosen model file
- `models/`: models TidyAI downloaded itself
- `journal/<run-id>/run.json` and `steps.jsonl`: one folder per run. `run.json` holds the request, what the model picked, the plan, your approval and the result. `steps.jsonl` records each file step before and after it runs, so Undo works even after a crash. History reads these files.

The UI needs the Rust core (it calls Tauri commands), so run it with `pnpm tauri dev`, not in a plain browser.

## Where to go next

- [ARCHITECTURE.md](ARCHITECTURE.md): how the pieces fit together
- [ROADMAP.md](ROADMAP.md): what's planned
- [CONTRIBUTING.md](../CONTRIBUTING.md): how to submit changes, and the safety rules they must follow

## Changing the app icon

Edit the files in `assets/logo/`, then regenerate every size:

```bash
pnpm tauri icon assets/logo/tidy-icon-1024.png
```
