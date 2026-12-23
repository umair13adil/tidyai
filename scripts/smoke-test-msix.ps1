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

# Ask Windows for the File Explorer entry the way Explorer does, and choose it.
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
[ComImport, Guid("a08ce4d0-fa25-44ab-b57c-c7b1c323e0b9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IExplorerCommand {
  void GetTitle(IntPtr items, [MarshalAs(UnmanagedType.LPWStr)] out string title);
  void GetIcon(IntPtr items, [MarshalAs(UnmanagedType.LPWStr)] out string icon);
  void GetToolTip(IntPtr items, [MarshalAs(UnmanagedType.LPWStr)] out string tip);
  void GetCanonicalName(out Guid name);
  void GetState(IntPtr items, bool slow, out uint state);
  void Invoke(IntPtr items, IntPtr context);
}
public static class ExplorerEntry {
  [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
  static extern void SHCreateItemFromParsingName(string path, IntPtr context, ref Guid id, out IntPtr item);
  [DllImport("shell32.dll", PreserveSig = false)]
  static extern void SHCreateShellItemArrayFromShellItem(IntPtr item, ref Guid id, out IntPtr items);
  public static string Choose(string clsid, string folder) {
    Guid itemId = new Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), listId = new Guid("b63ea76d-1f85-456f-a19c-48159efa858b");
    IntPtr item, items;
    SHCreateItemFromParsingName(folder, IntPtr.Zero, ref itemId, out item);
    SHCreateShellItemArrayFromShellItem(item, ref listId, out items);
    var command = (IExplorerCommand)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid(clsid), true));
    string title; uint state;
    command.GetTitle(items, out title);
    command.GetState(items, true, out state);
    if (state != 0) throw new Exception("The entry is hidden for a folder");
    command.Invoke(items, IntPtr.Zero);
    return title;
  }
}
"@
$Folder = New-Item -ItemType Directory -Force (Join-Path $env:TEMP "Folder with spaces")
$Title = [ExplorerEntry]::Choose("ED6B5F36-DDAD-4524-909D-F5258DD42C38", $Folder.FullName)
if ($Title -ne "Open in TidyAI") { throw "Unexpected File Explorer entry: $Title" }
$App = $null
foreach ($i in 1..30) {
  Start-Sleep -Seconds 1
  $App = Get-Process tidy -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq "TidyAI" }
  if ($App) { break }
}
if (-not $App) { throw "The File Explorer entry did not open TidyAI" }
# A window that is still loading its page can miss the request to close.
Start-Sleep -Seconds 5
$App.CloseMainWindow() | Out-Null
if (-not $App.WaitForExit(10000)) { throw "TidyAI did not close" }

Remove-AppxPackage $Package.PackageFullName
Write-Host "$($Package.PackageFullName) installed, opened, opened from File Explorer and closed"
