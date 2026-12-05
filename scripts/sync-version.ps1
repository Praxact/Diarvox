# Compatibility wrapper. The cross-platform implementation lives in
# scripts/sync-version.mjs so Windows and Linux run identical logic.
# Usage:  powershell -File scripts/sync-version.ps1 [-Quiet]
param(
    [switch]$Quiet
)
$ErrorActionPreference = "Stop"

$nodeArgs = @("$PSScriptRoot/sync-version.mjs")
if ($Quiet) {
    $nodeArgs += "--quiet"
}

& node @nodeArgs
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}
