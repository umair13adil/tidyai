# Downloads a pinned llama.cpp release for Windows, verifies its checksum and installs
# `llama-server` as src-tauri\binaries\llama-server-<target-triple>.exe
#
# To upgrade: change $Tag here and in fetch-llama-server.sh, and update the SHA-256
# values from https://github.com/ggml-org/llama.cpp/releases
$ErrorActionPreference = "Stop"

$Tag  = "b13327"
$Root = Split-Path -Parent $PSScriptRoot
$Dest = Join-Path $Root "src-tauri\binaries"

if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") {
  $Triple = "aarch64-pc-windows-msvc"; $Platform = "win-vulkan-arm64"
  $Sha = "1ca4475bbccde7df4f7b3426ef9ec8f328dec9e4c5fba779fb239b1bc38f6a13"
} else {
  $Triple = "x86_64-pc-windows-msvc"; $Platform = "win-vulkan-x64"
  $Sha = "987ea7db1b48eb716e707734f64ce2c39dfb08bec861f4cf56eb0890d3858d3e"
}

$Url = "https://github.com/ggml-org/llama.cpp/releases/download/$Tag/llama-$Tag-bin-$Platform.zip"
$Tmp = Join-Path $env:TEMP ("llama-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
  $Zip = Join-Path $Tmp "llama.zip"
  Write-Host "Downloading $Url"
  Invoke-WebRequest $Url -OutFile $Zip -UseBasicParsing
  if ((Get-FileHash $Zip -Algorithm SHA256).Hash -ne $Sha) { throw "Checksum mismatch for $Url" }

  $Out = Join-Path $Tmp "llama"
  Expand-Archive $Zip -DestinationPath $Out
  $Bin = Get-ChildItem -Path $Out -Recurse -Filter "llama-server.exe" | Select-Object -First 1
  if (-not $Bin) { throw "llama-server.exe was not found in the archive" }

  New-Item -ItemType Directory -Force -Path $Dest | Out-Null
  Copy-Item (Join-Path $Bin.DirectoryName "*") $Dest -Recurse -Force
  Move-Item (Join-Path $Dest "llama-server.exe") (Join-Path $Dest "llama-server-$Triple.exe") -Force
  Write-Host "Installed $Dest\llama-server-$Triple.exe"
} finally {
  Remove-Item $Tmp -Recurse -Force
}
