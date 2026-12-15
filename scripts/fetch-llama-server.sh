#!/usr/bin/env bash
# Downloads a pinned llama.cpp release for this machine, verifies its checksum and
# installs `llama-server` as src-tauri/binaries/llama-server-<target-triple>.
#
# To upgrade: change TAG here and in fetch-llama-server.ps1, and update the SHA-256
# values from https://github.com/ggml-org/llama.cpp/releases
set -euo pipefail

TAG="b13327"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/src-tauri/binaries"

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)
    TRIPLE="aarch64-apple-darwin"; PLATFORM="macos-arm64"
    SHA="362037b54d1471682ce5fc1c5fdeaaa63862ea0036c444ee2fdaf38370260a18" ;;
  Linux-x86_64)
    TRIPLE="x86_64-unknown-linux-gnu"; PLATFORM="ubuntu-vulkan-x64"
    SHA="311e66c056bab2c09c9ff85c72f5cb78d2dc63278c18e16bc8e925f460d74aa4" ;;
  Linux-aarch64)
    TRIPLE="aarch64-unknown-linux-gnu"; PLATFORM="ubuntu-vulkan-arm64"
    SHA="4d97c40b413e75c82f5af4aa3ea1fdc25f394d1e7d43c063e293d6b613a40070" ;;
  *)
    echo "No prebuilt llama.cpp for $(uname -s)-$(uname -m)." >&2
    echo "Build it from source: https://github.com/ggml-org/llama.cpp" >&2
    echo "Then copy llama-server to $DEST/llama-server-<target-triple>" >&2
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
# Copy the server together with the shared libraries it loads from its own folder.
cp -R "$(dirname "$BIN")"/. "$DEST/"
mv -f "$DEST/llama-server" "$DEST/llama-server-$TRIPLE"
chmod +x "$DEST/llama-server-$TRIPLE"
echo "Installed $DEST/llama-server-$TRIPLE"
