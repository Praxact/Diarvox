# Syncs the app version from shared/app-version.json into every file the release
# build reads. Edit only shared/app-version.json, then run this script (or
# `npm run release:installer`, which runs it before the build).
#
# Usage:  powershell -File scripts/sync-version.ps1
param(
    [switch]$Quiet
)
$ErrorActionPreference = "Stop"

$repo = Split-Path -Parent $PSScriptRoot
$versionFile = Join-Path $repo "shared/app-version.json"

if (-not (Test-Path -LiteralPath $versionFile)) {
    throw "Version file not found: $versionFile"
}

$versionInfo = Get-Content -LiteralPath $versionFile -Raw | ConvertFrom-Json
$version = ([string]$versionInfo.version).Trim()

if ([string]::IsNullOrWhiteSpace($version)) {
    throw "shared/app-version.json must contain a non-empty `"version`" string."
}
if ($version -notmatch '^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$') {
    throw "shared/app-version.json version '$version' is not a valid semantic version."
}

function Set-VersionMatch {
    param(
        [string]$Path,
        [string]$Pattern,
        [string]$Replacement,
        [string]$Label
    )

    if (-not (Test-Path -LiteralPath $Path)) {
        throw "$Label not found: $Path"
    }

    $text = [System.IO.File]::ReadAllText($Path)
    $found = [regex]::Matches($text, $Pattern)
    if ($found.Count -ne 1) {
        throw "${Label}: expected exactly one version match, found $($found.Count)."
    }

    $updated = [regex]::Replace($text, $Pattern, $Replacement)
    if ($updated -eq $text) {
        Write-Host "    unchanged $Label"
        return
    }

    # PowerShell 5.1's Set-Content -Encoding UTF8 writes a BOM; these files do not use one.
    [System.IO.File]::WriteAllText($Path, $updated, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host "    updated   $Label"
}

if (-not $Quiet) {
    Write-Host "==> Syncing app version $version from shared/app-version.json"
}

Set-VersionMatch `
    -Path (Join-Path $repo "src-tauri/tauri.conf.json") `
    -Pattern '(?m)^(\s*"version"\s*:\s*")[^"]*(")' `
    -Replacement ('${1}' + $version + '${2}') `
    -Label "src-tauri/tauri.conf.json"

Set-VersionMatch `
    -Path (Join-Path $repo "src-tauri/Cargo.toml") `
    -Pattern '(?m)^(\s*version\s*=\s*")[^"]*(")' `
    -Replacement ('${1}' + $version + '${2}') `
    -Label "src-tauri/Cargo.toml"

Set-VersionMatch `
    -Path (Join-Path $repo "website/src/site.ts") `
    -Pattern '(?m)(const INSTALLER\s*=\s*[''"])[^''"]+([''"];)' `
    -Replacement ('${1}Diarvox_' + $version + '_x64-setup.exe${2}') `
    -Label "website/src/site.ts"

if (-not $Quiet) {
    Write-Host "    installer: Diarvox_${version}_x64-setup.exe"
    Write-Host ""
    Write-Host "Version files synced. Build with: npm run release:installer"
}
