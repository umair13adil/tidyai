# Contributing to TidyAI

Thanks for helping make TidyAI better! This guide explains how to get set up and how changes get merged.

## Ways to help

- **Report bugs** using the bug report template. Include your OS, RAM, GPU and the TidyAI version.
- **Test on your hardware.** Reports from low-RAM laptops and different GPUs are especially useful.
- **Suggest features** using the feature request template.
- **Write code or docs.** Look for issues labelled `good first issue` or `help wanted`.

## Development setup

Follow [Build from source](README.md#build-from-source) in the README, then:

```bash
pnpm tauri dev          # run the app with hot reload
cargo test  --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo fmt   --manifest-path src-tauri/Cargo.toml
```

## Pull requests

1. Fork the repo and create a branch from `main` (for example `feat/bulk-rename` or `fix/undo-crash`).
2. Keep each PR focused on one change.
3. Add or update tests for anything in `src-tauri/src/policy`, `executor` or `journal`. These protect users' files, so they need tests.
4. Make sure `cargo fmt`, `cargo clippy` and `cargo test` pass.
5. Use [Conventional Commits](https://www.conventionalcommits.org) for commit messages, such as `feat: add date-based organize`.
6. Open the PR and fill in the template.

## Safety rules for code changes

TidyAI edits people's real files, so a few rules are non-negotiable:

- The model **never** executes anything directly. It only proposes a plan that the Rust core validates.
- No code path may permanently delete user files. "Remove" means moving to a TidyAI holding folder or the OS trash.
- Every file operation must be written to the journal **before** it runs, so it can be undone.
- No shell execution and no network calls other than the local llama-server and the model download.

## Code of Conduct

By taking part you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## License

By contributing, you agree that your contributions are licensed under the [Apache License 2.0](LICENSE).
