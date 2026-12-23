# Runs the Windows App Certification Kit on the test package. Needs an
# administrator. Fails if a required test fails.
$ErrorActionPreference = "Stop"

$Out    = Join-Path (Split-Path -Parent $PSScriptRoot) "out"
$Test   = Get-ChildItem (Join-Path $Out "*_test.msix") | Select-Object -First 1
$Report = Join-Path $Out "certification-report.xml"
$Kit    = "${env:ProgramFiles(x86)}\Windows Kits\10\App Certification Kit\appcert.exe"
if (-not (Test-Path $Kit)) { throw "The Windows App Certification Kit is not installed" }
if (Test-Path $Report) { Remove-Item $Report }

& $Kit reset
& $Kit test -appxpackagepath $Test.FullName -reportoutputpath $Report
if (-not (Test-Path $Report)) { throw "No report was written" }

$Result = ([xml](Get-Content $Report -Raw)).REPORT
foreach ($t in $Result.REQUIREMENTS.REQUIREMENT.TEST) {
  $Outcome = $t.RESULT.InnerText.Trim()
  Write-Host ("{0,-10} {1}{2}" -f $Outcome, $t.NAME, $(if ($t.OPTIONAL -eq "TRUE") { " (optional)" }))
  if ($Outcome -ne "PASS") { $t.MESSAGES.MESSAGE | ForEach-Object { Write-Host "           $($_.TEXT)" } }
}
Write-Host "::notice title=Windows App Certification Kit::$($Result.OVERALL_RESULT)"
if ($Result.OVERALL_RESULT -eq "FAIL") { throw "Certification failed" }
