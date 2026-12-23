# Packs the release build into out\: an unsigned MSIX for Partner Center, which the
# Store signs, and a copy signed with a throwaway certificate for testing on a PC.
#
# Run after: scripts\fetch-llama-server.ps1, pnpm notices, pnpm bundle
$ErrorActionPreference = "Stop"

$Root    = Split-Path -Parent $PSScriptRoot
$Tauri   = Join-Path $Root "src-tauri"
$Out     = Join-Path $Root "out"
$Layout  = Join-Path $Out "layout"
$Version = (Get-Content (Join-Path $Tauri "tauri.conf.json") -Raw | ConvertFrom-Json).version

$Sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
  Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $Sdk) { throw "The Windows SDK is not installed" }
function Invoke-Sdk([string]$Tool) {
  & (Join-Path $Sdk.DirectoryName $Tool) @args
  if ($LASTEXITCODE -ne 0) { throw "$Tool failed with exit code $LASTEXITCODE" }
}

cargo build --release --manifest-path (Join-Path $Tauri "Cargo.toml") -p tidy-explorer-menu
if ($LASTEXITCODE -ne 0) { throw "The File Explorer entry did not build" }

if (Test-Path $Layout) { Remove-Item $Layout -Recurse -Force }
New-Item -ItemType Directory -Force -Path $Layout | Out-Null
Copy-Item (Join-Path $Tauri "target\release\tidy.exe") $Layout
Copy-Item (Join-Path $Tauri "target\release\tidy_explorer_menu.dll") $Layout
Copy-Item (Join-Path $Tauri "engine") $Layout -Recurse
Copy-Item (Join-Path $Tauri "msix\Assets") $Layout -Recurse
Copy-Item (Join-Path $Tauri "THIRD-PARTY-NOTICES.txt") $Layout
Copy-Item (Join-Path $Root "LICENSE") (Join-Path $Layout "LICENSE.txt")

$Manifest = [xml](Get-Content (Join-Path $Tauri "msix\AppxManifest.xml") -Raw)
$Manifest.Package.Identity.Version = "$Version.0"
$Manifest.Save((Join-Path $Layout "AppxManifest.xml"))

# The resource index lets Windows pick the right icon size.
$Config = Join-Path $Out "priconfig.xml"
Invoke-Sdk makepri.exe createconfig /cf $Config /dq en-US /pv 10.0.0 /o
Invoke-Sdk makepri.exe new /pr $Layout /cf $Config /mn (Join-Path $Layout "AppxManifest.xml") /of (Join-Path $Layout "resources.pri") /o

$Store = Join-Path $Out "TidyAI_${Version}_x64_store.msix"
$Test  = Join-Path $Out "TidyAI_${Version}_x64_test.msix"
Invoke-Sdk makeappx.exe pack /d $Layout /p $Store /o
Copy-Item $Store $Test -Force

$Cert = New-SelfSignedCertificate -Type Custom -Subject $Manifest.Package.Identity.Publisher `
  -KeyUsage DigitalSignature -FriendlyName "TidyAI test" -CertStoreLocation "Cert:\CurrentUser\My" `
  -NotAfter (Get-Date).AddDays(30) `
  -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
try {
  Export-Certificate -Cert $Cert -FilePath (Join-Path $Out "TidyAI_test.cer") | Out-Null
  Invoke-Sdk signtool.exe sign /fd SHA256 /sha1 $Cert.Thumbprint $Test
} finally {
  Remove-Item "Cert:\CurrentUser\My\$($Cert.Thumbprint)"
}
Write-Host "Packed $Store and $Test"
