#!/usr/bin/env bash
# Downloads a pinned llama.cpp release for this machine, verifies its checksum and
# installs `llama-server` and the libraries it needs in src-tauri/engine/.
#
# To upgrade: change TAG here and in fetch-llama-server.ps1, and update the SHA-256
# values from https://github.com/ggml-org/llama.cpp/releases
set -euo pipefail

TAG="b13327"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/src-tauri/engine"

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)
    PLATFORM="macos-arm64"
    SHA="362037b54d1471682ce5fc1c5fdeaaa63862ea0036c444ee2fdaf38370260a18" ;;
  Linux-x86_64)
    PLATFORM="ubuntu-vulkan-x64"
    SHA="311e66c056bab2c09c9ff85c72f5cb78d2dc63278c18e16bc8e925f460d74aa4" ;;
  Linux-aarch64)
    PLATFORM="ubuntu-vulkan-arm64"
    SHA="4d97c40b413e75c82f5af4aa3ea1fdc25f394d1e7d43c063e293d6b613a40070" ;;
  *)
    echo "No prebuilt llama.cpp for $(uname -s)-$(uname -m)." >&2
    echo "Build it from source: https://github.com/ggml-org/llama.cpp" >&2
    echo "Then copy llama-server to $DEST/llama-server" >&2
    exit 1 ;;
esac

URL="https://github.com/ggml-org/llama.cpp/releases/download/$TAG/llama-$TAG-bin-$PLATFORM.tar.gz"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "Downloading $URL"
curl -fL "$URL" -o "$TMP/llama.tar.gz"

if command -v sha256sum >/dev/null; then
  ACTUAL="$(sha256sum "$TMP/llama.tar.gz" | cut -d' ' -f1)"
else
  ACTUAL="$(shasum -a 256 "$TMP/llama.tar.gz" | cut -d' ' -f1)"
fi
if [ "$ACTUAL" != "$SHA" ]; then
  echo "Checksum mismatch: expected $SHA, got $ACTUAL" >&2
  exit 1
fi

mkdir "$TMP/llama"
tar -xzf "$TMP/llama.tar.gz" -C "$TMP/llama"
BIN="$(find "$TMP/llama" -type f -name llama-server | head -n1)"
if [ -z "$BIN" ]; then
  echo "llama-server was not found in the archive" >&2
  exit 1
fi

mkdir -p "$DEST"
# Copy the server, the libraries it loads from its own folder and the licenses.
# The other command line tools in the archive are not needed.
SRC="$(dirname "$BIN")"
cp -f "$BIN" "$DEST/"
find "$SRC" -maxdepth 1 \( -name '*.so*' -o -name '*.dylib' -o -name '*.metal' -o -name 'LICENSE*' \) \
  ! -name '*rpc*' ! -name '*-bench-impl*' ! -name '*-cli-impl*' ! -name '*-completion-impl*' \
  ! -name '*-fit-params-impl*' ! -name '*-perplexity-impl*' ! -name '*-quantize-impl*' \
  -exec cp -Rf {} "$DEST/" \;
chmod +x "$DEST/llama-server"
"$DEST/llama-server" --version
echo "Installed $DEST/llama-server"
