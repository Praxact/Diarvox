# Stages nemo-speech.exe + its required DLLs next to OffRecord.exe
# inside the repo's own src-tauri/target/release (NOT an external C:/ dir).
# Twin of bundle-whisper-cli.ps1 for the diarization sidecar.
# Run after `cargo build --release --manifest-path src-tauri/Cargo.toml`.
# NOTE: the GGUF weights are NOT staged here — they download on demand
# via the `download_diarization_model` command (see models.rs).
# NOTE: nemo's ggml.dll/ggml-base.dll/ggml-cpu.dll share filenames with
# whisper's same-named DLLs, so the two staging scripts overwrite each other
# in this flat dev dir — re-run the other script when switching dev focus.
# The INSTALLED layout is unaffected: bundle resources keep vendor/whisper/
# and vendor/nemo/ in separate dirs, and each exe loads its own siblings.
$ErrorActionPreference = "Stop"

# Resolve repo root = parent of this script's directory (scripts/ lives in the repo root).
$repo = Split-Path -Parent $PSScriptRoot
# Runtime binary is vendored in-repo (source-built per the speaker
# diarization plan, Phase 1; the repo copy is the canonical one).
$src = "$repo/vendor/nemo"
$dst = "$repo/src-tauri/target/release"

if (-not (Test-Path "$src/nemo-speech.exe")) {
    Write-Error "nemo-speech.exe not found at $src - build it per .project/plans/workspace-speaker-diarization-plan.md Phase 1 first"
}

foreach ($f in Get-ChildItem "$src/nemo-speech.exe", "$src/*.dll") {
    Copy-Item $f.FullName "$dst/" -Force
    Write-Host "  staged $($f.Name)"
}

Write-Host "Done. nemo-speech sidecar staged in $dst next to OffRecord.exe."
