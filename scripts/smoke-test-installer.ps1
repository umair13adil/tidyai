# Installs the NSIS installer without its window, opens a folder with the command that
# File Explorer would run, then uninstalls. Meant for CI.
$ErrorActionPreference = "Stop"

$Setup = Get-ChildItem (Join-Path (Split-Path -Parent $PSScriptRoot) "src-tauri/target/release/bundle/nsis/*.exe") | Select-Object -First 1
$Key   = "HKCU:\Software\Classes\Directory\shell\TidyAI"

Start-Process $Setup.FullName -ArgumentList "/S" -Wait
$Command = (Get-ItemProperty "$Key\command")."(default)"
if ($Command -notmatch '^"(?<exe>[^"]+)" "%1"$') { throw "Unexpected Explorer command: $Command" }
$Exe = $Matches.exe

$Folder = New-Item -ItemType Directory -Force (Join-Path $env:TEMP "Folder with spaces")
$App = Start-Process $Exe -ArgumentList "`"$($Folder.FullName)`"" -PassThru
foreach ($i in 1..30) {
  Start-Sleep -Seconds 1
  $App.Refresh()
  if ($App.HasExited -or $App.MainWindowTitle -eq "TidyAI") { break }
}
if ($App.HasExited -or $App.MainWindowTitle -ne "TidyAI") { throw "The TidyAI window did not open within 30 seconds" }
# A window that is still loading its page can miss the request to close, and on a busy
# machine loading takes a while. So ask again until it closes.
foreach ($i in 1..6) {
  Start-Sleep -Seconds 5
  $App.Refresh()
  if ($App.HasExited) { break }
  Write-Host "Asking TidyAI to close ($i)"
  $App.CloseMainWindow() | Out-Null
}
if (-not $App.WaitForExit(10000)) { throw "TidyAI did not close" }

$Uninstall = Join-Path (Split-Path -Parent $Exe) "uninstall.exe"
Start-Process $Uninstall -ArgumentList "/S" -Wait
# The uninstaller continues in a copy of itself, so give it a moment.
foreach ($i in 1..30) {
  if (-not (Test-Path $Key) -and -not (Test-Path $Exe)) { break }
  Start-Sleep -Seconds 1
}
if (Test-Path $Key) { throw "The Explorer entry is still there after uninstalling" }
if (Test-Path $Exe) { throw "TidyAI is still there after uninstalling" }
Write-Host "Installer: installed, opened a folder and uninstalled"
