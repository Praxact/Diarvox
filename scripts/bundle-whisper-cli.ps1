# Bundles whisper-cli.exe + its required DLLs + models next to OffRecord.exe
# inside the repo's own src-tauri/target/release (NOT an external C:/ dir).
# Run after `cargo build --release --manifest-path src-tauri/Cargo.toml`. See BUILD_WHISPER_CLI.md for details.
$ErrorActionPreference = "Stop"

# Resolve repo root = parent of this script's directory (scripts/ lives in the repo root).
$repo = Split-Path -Parent $PSScriptRoot
# Runtime binaries are vendored in-repo (built once per BUILD_WHISPER_CLI.md
# from C:/whisper-vulkan-test; the repo copy is the canonical one).
$src = "$repo/vendor/whisper"
$dst = "$repo/src-tauri/target/release"

if (-not (Test-Path "$src/whisper-cli.exe")) {
    Write-Error "whisper-cli.exe not found at $src - copy it there per BUILD_WHISPER_CLI.md first"
}

$files = @(
    "whisper-cli.exe",
    "whisper.dll",
    "ggml.dll",
    "ggml-base.dll",
    "ggml-cpu.dll",
    "ggml-vulkan.dll"
)

foreach ($f in $files) {
    Copy-Item "$src/$f" "$dst/$f" -Force
    Write-Host "  bundled $f"
}

# Models live in repo/models/; the daemon resolves them next to the exe first,
# then two levels up (repo root) - so copy them alongside the exe too so the
# bundle is fully self-contained when copied elsewhere.
New-Item -ItemType Directory -Force -Path "$dst/models" | Out-Null
foreach ($m in @("ggml-base.en.bin", "ggml-base.bin", "ggml-small.en.bin", "ggml-small.bin")) {
    if (Test-Path "$repo/models/$m") {
        Copy-Item "$repo/models/$m" "$dst/models/" -Force
        Write-Host "  bundled models/$m"
    }
}

Write-Host "Done. Standalone bundle in $dst (6 whisper files + OffRecord.exe + bundled models)."