# Downloads a pinned llama.cpp release for Windows, verifies its checksum and installs
# `llama-server.exe` and the DLLs it needs in src-tauri\engine\
#
# To upgrade: change $Tag here and in fetch-llama-server.sh, and update the SHA-256
# values from https://github.com/ggml-org/llama.cpp/releases
$ErrorActionPreference = "Stop"

$Tag  = "b13327"
$Root = Split-Path -Parent $PSScriptRoot
$Dest = Join-Path $Root "src-tauri\engine"

if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") {
  $Platform = "win-vulkan-arm64"
  $Sha = "1ca4475bbccde7df4f7b3426ef9ec8f328dec9e4c5fba779fb239b1bc38f6a13"
} else {
  $Platform = "win-vulkan-x64"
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
  # The server, the DLLs it loads and the licenses. The other tools are not needed.
  $Skip = '(rpc|bench-impl|cli-impl|completion-impl|fit-params-impl|perplexity-impl|quantize-impl)'
  Get-ChildItem $Bin.DirectoryName -File |
    Where-Object { $_.Name -eq "llama-server.exe" -or $_.Extension -eq ".dll" -or $_.Name -like "LICENSE*" } |
    Where-Object { $_.Name -notmatch $Skip } |
    Copy-Item -Destination $Dest -Force

  # llama-server needs the Visual C++ runtime, which a new PC may not have.
  $VsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
  $Vs = if (Test-Path $VsWhere) { & $VsWhere -latest -products * -property installationPath }
  $Arch = if ($Platform -like "*arm64") { "arm64" } else { "x64" }
  $Crt = if ($Vs) {
    Get-ChildItem "$Vs\VC\Redist\MSVC\*\$Arch\Microsoft.VC*.CRT" -Directory | Sort-Object FullName | Select-Object -Last 1
  }
  if ($Crt) {
    "msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll" |
      Where-Object { Test-Path (Join-Path $Crt.FullName $_) } |
      ForEach-Object { Copy-Item (Join-Path $Crt.FullName $_) $Dest -Force }
  } else {
    Write-Warning "Visual C++ runtime files not found. The engine will only start on PCs that have them."
  }

  & (Join-Path $Dest "llama-server.exe") --version
  if ($LASTEXITCODE -ne 0) { throw "llama-server.exe does not start" }
  Write-Host "Installed $Dest\llama-server.exe"
} finally {
  Remove-Item $Tmp -Recurse -Force
}
