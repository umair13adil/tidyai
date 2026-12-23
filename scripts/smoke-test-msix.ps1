# Installs the test package, starts it like a user would and checks that the window
# opens. Meant for CI: it trusts the throwaway certificate on this machine.
$ErrorActionPreference = "Stop"

$Out  = Join-Path (Split-Path -Parent $PSScriptRoot) "out"
$Test = Get-ChildItem (Join-Path $Out "*_test.msix") | Select-Object -First 1
Import-Certificate -FilePath (Join-Path $Out "TidyAI_test.cer") -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
Add-AppxPackage -Path $Test.FullName
$Package = Get-AppxPackage -Name "UmairAdil.TidyAI"
if ($Package.PackageFamilyName -ne "UmairAdil.TidyAI_mnx95e59h6788") {
  throw "Package family name is $($Package.PackageFamilyName), which doesn't match Partner Center"
}

Start-Process "shell:AppsFolder\$($Package.PackageFamilyName)!TidyAI"
$App = $null
foreach ($i in 1..30) {
  Start-Sleep -Seconds 1
  $App = Get-Process tidy -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq "TidyAI" }
  if ($App) { break }
}
if (-not $App) { throw "The TidyAI window did not open within 30 seconds" }

# Keep a picture of the window with the build.
Start-Sleep -Seconds 5
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$Screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$Image  = New-Object System.Drawing.Bitmap $Screen.Width, $Screen.Height
[System.Drawing.Graphics]::FromImage($Image).CopyFromScreen(0, 0, 0, 0, $Image.Size)
$Image.Save((Join-Path $Out "smoke-test.png"))

$App.Refresh()
if ($App.HasExited) { throw "TidyAI closed by itself" }
$App.CloseMainWindow() | Out-Null
if (-not $App.WaitForExit(10000)) { throw "TidyAI did not close" }
Remove-AppxPackage $Package.PackageFullName
Write-Host "$($Package.PackageFullName) installed, opened and closed"
