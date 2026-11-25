# Syncs the app version from shared/app-version.json, then stages the freshly-built
# NSIS installer into the website's downloads folder and rebuilds the site, so the
# published download can never drift from the binary Tauri actually produced.
# `npx tauri build` only writes to src-tauri/target/release/bundle/nsis - nothing
# copies it onward, which has already served a stale installer once (the icon fix
# looked applied but the website was still handing out the old globe-icon build).
#
# Running this before a build only syncs the version files and tells you to build.
# `npm run release:installer` syncs, builds, then runs this script with -RequireBuild.
#
# Usage:  powershell -File scripts/stage-installer.ps1
#         powershell -File scripts/stage-installer.ps1 -RequireBuild
param(
    [switch]$RequireBuild
)
$ErrorActionPreference = "Stop"

$repo = Split-Path -Parent $PSScriptRoot

& "$PSScriptRoot/sync-version.ps1" -Quiet

$versionInfo = Get-Content "$repo/shared/app-version.json" -Raw | ConvertFrom-Json
$version = $versionInfo.version
$conf = Get-Content "$repo/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
$expected = "Diarvox_${version}_x64-setup.exe"
$built = "$repo/src-tauri/target/release/bundle/nsis/$expected"
$staged = "$repo/website/public/downloads"
$dist = "$repo/website/dist/downloads"

Write-Host "==> Verifying bundle config"
# The installer icon was silently absent once because bundle.windows.nsis.installerIcon
# was unset: Tauri emitted `!define INSTALLERICON ""`, so makensis fell back to the icon
# baked into its own stub and the download showed a generic globe instead of the logo.
# The .ico can sit in bundle.icon and still be ignored, so assert this key directly.
$installerIcon = $conf.bundle.windows.nsis.installerIcon
if (-not $installerIcon) {
    Write-Error @"
bundle.windows.nsis.installerIcon is not set in src-tauri/tauri.conf.json.
The build will succeed but the installer will get NSIS's default icon.
Add:  "windows": { "nsis": { "installerIcon": "icons/icon.ico" } }
"@
}
$iconPath = Join-Path "$repo/src-tauri" $installerIcon
if (-not (Test-Path $iconPath)) {
    Write-Error "installerIcon points at $installerIcon but that file does not exist."
}
Write-Host "    installerIcon: $installerIcon"

if (-not (Test-Path $built)) {
    if ($RequireBuild) {
        Write-Error @"
$expected not found in src-tauri/target/release/bundle/nsis.
Run: npm run release:installer
"@
    }
    Write-Host ""
    Write-Host "Version files are synced to $version, but $expected has not been built yet."
    Write-Host "Run: npm run release:installer"
    exit 0
}
Write-Host "    built: $expected ($([math]::Round((Get-Item $built).Length / 1MB, 1)) MB)"

Write-Host "==> Checking the website links this filename"
# site.ts hardcodes the installer filename, so a version bump without a matching edit
# here leaves the download button pointing at a file that no longer exists (a 404 that
# only shows up after deploy). Fail here rather than shipping it.
$siteTs = Get-Content "$repo/website/src/site.ts" -Raw
if ($siteTs -match "const INSTALLER\s*=\s*['`"]([^'`"]+)['`"]") {
    $linked = $Matches[1]
    if ($linked -ne $expected) {
        Write-Error @"
website/src/site.ts links '$linked' but shared/app-version.json builds '$expected'.
Run: powershell -File scripts/sync-version.ps1
"@
    }
    Write-Host "    site.ts links: $linked"
} else {
    Write-Error "Could not find the INSTALLER constant in website/src/site.ts - update this check."
}

Write-Host "==> Staging into website/public/downloads"
New-Item -ItemType Directory -Force -Path $staged | Out-Null
Copy-Item $built "$staged/$expected" -Force

# Drop installers from earlier versions so the folder only ever serves one binary.
Get-ChildItem $staged -Filter "Diarvox_*_x64-setup.exe" |
    Where-Object { $_.Name -ne $expected } |
    ForEach-Object {
        Write-Host "    removing stale $($_.Name)"
        Remove-Item $_.FullName -Force
    }

$srcHash = (Get-FileHash $built -Algorithm SHA256).Hash
$dstHash = (Get-FileHash "$staged/$expected" -Algorithm SHA256).Hash
if ($srcHash -ne $dstHash) {
    Write-Error "Staged copy does not match the built installer - the copy was incomplete."
}
Write-Host "    sha256: $($srcHash.ToLower())"

Write-Host "==> Rebuilding the website so dist/ matches"
# dist/downloads is a separate copy made at site build time. Skipping this leaves the
# deployable output serving the previous installer even though public/ is correct.
Push-Location "$repo/website"
try { npm run build } finally { Pop-Location }

if (Test-Path $dist) {
    $distHash = (Get-FileHash "$dist/$expected" -Algorithm SHA256).Hash
    if ($distHash -ne $srcHash) {
        Write-Error "website/dist/downloads/$expected does not match the build."
    }
    Write-Host "    dist/ verified"
} else {
    Write-Error "website/dist/downloads was not produced by the site build."
}

Write-Host ""
Write-Host "Staged $expected to website/public/downloads and website/dist/downloads."
Write-Host "Both verified against the built installer."
