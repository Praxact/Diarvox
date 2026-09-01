# Building `whisper-cli.exe` with Vulkan (for `transcribe.exe` subprocess)

This documents the exact steps that produced the working `C:/whisper-vulkan-test/whisper.cpp/build/bin/Release/whisper-cli.exe` used by the daemon's subprocess path. It exists because the normal `whisper-rs` static link (via `whisper-rs-sys` 0.15's vendored `whisper.cpp`) currently hits a shader-gen stub bug (`topk_nary_search` 36-byte empty `.cpp`) and the `tray-icon` + `whisper-rs-sys` MSVC FileTracker + `path-with-spaces` build is fragile. Building whisper.cpp standalone outside Cargo sidesteps all of that.

## Why standalone

* `transcribe` is a Tauri app (`cargo build` embeds `src/ui/dist`), so `cargo run` should not also be responsible for compiling a 150-file CUDA/Vulkan C++ project inside its `OUT_DIR` on an 8GB machine.
* The standalone `whisper-cli` is built once in a clean, no-space path and then bundled **next to** `transcribe.exe` at runtime. The Rust daemon just spawns it.

## Prerequisites

* Visual Studio 2022 (MSVC 14.51) with C++ Desktop workload
* CMake ≥ 3.19 (`C:/Program Files/Microsoft Visual Studio/18/Community/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe`)
* Vulkan SDK 1.4.357.0 at `C:/VulkanSDK/1.4.357.0` (`VULKAN_SDK` env var set by the installer, `Bin/glslc.exe` must be on `PATH` or found via `VULKAN_SDK`)
* `VULKAN_SDK` must be set in the shell that runs CMake (the installer sets it for new shells)
* Git

## One-time setup (clean path, no spaces)

```powershell
mkdir C:/whisper-vulkan-test
cd C:/whisper-vulkan-test
git clone --depth 1 https://github.com/ggerganov/whisper.cpp
cd whisper.cpp
```

## Configure + build (Release, Vulkan, parallel 1 to stay under 8GB)

```powershell
$env:VULKAN_SDK = "C:/VulkanSDK/1.4.357.0"
& "C:/Program Files/Microsoft Visual Studio/18/Community/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe" -B build -DGGML_VULKAN=ON -DCMAKE_BUILD_TYPE=Release

& "C:/Program Files/Microsoft Visual Studio/18/Community/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe" --build build --config Release --parallel 1
# Produces: build/bin/Release/whisper-cli.exe  (and whisper-server.exe, bench, etc.)
```

If the configure step complains about `glslc` not found, ensure `C:/VulkanSDK/1.4.357.0/Bin` is on `PATH` or `VULKAN_SDK` is correct. If the build fails with `topk_nary_search` stub (36-byte `.cpp`), the fix that worked on this machine was to delete the stale `topk_nary_search.comp.cpp` (which the generator had written as a stub after a failed glslc run) and let the FileTracker-clean rebuild regenerate it:

```powershell
Remove-Item build/ggml/src/ggml-vulkan/topk_nary_search.comp.cpp -Force
Remove-Item build/ggml/src/ggml-vulkan/ggml-vulkan.dir -Recurse -Force
Remove-Item build/ggml/src/ggml-vulkan/Release/ggml-vulkan.lib -Force
# then re-run the cmake --build above
```

## Validate

```powershell
# Should print "ggml_vulkan: Found 1 Vulkan devices: Vega 8" then timings:
.\build\bin\Release\whisper-cli.exe -m C:/Users/Administrator/Desktop/AI\ Folder/.project-hub/transcribe/models/ggml-tiny.bin -f C:/Users/Administrator/Desktop/AI\ Folder/.project-hub/transcribe/src/test/sample1.wav -t 4 --device 0
# Without --device 0 it falls back to CPU (no "Vulkan" line, ~10s vs ~3s on base).
```

## Bundling for `transcribe.exe`

**IMPORTANT:** `whisper-cli.exe` (479KB) is **not standalone** — it dynamically links
against five DLLs from the same build tree. Copying only the two exes gives a
silent `exit 127` launch failure (Windows DLL-not-found).

The runtime files are **vendored in-repo** at `vendor/whisper/` (the canonical
copy), and `bundle-whisper-cli.ps1` copies them + the model into
`target/release/` next to `transcribe.exe` after `cargo build --release`:

```powershell
cd <repo>
cargo build --release
powershell -ExecutionPolicy Bypass -File bundle-whisper-cli.ps1
```

Required set (verified with `dumpbin /dependents` + clean-folder launch test):

| File | Why |
|---|---|
| `whisper-cli.exe` | the binary we spawn |
| `whisper.dll` | whisper.cpp library (pulls ggml.dll) |
| `ggml.dll` | core ggml (pulls ggml-base/cpu/vulkan) |
| `ggml-base.dll` | shared base (required by all of the above) |
| `ggml-cpu.dll` | CPU backend (used for non-Vulkan fallback) |
| `ggml-vulkan.dll` | 54MB Vulkan backend + embedded shader blobs |

`vulkan-1.dll` is **not** bundled — it's the GPU-driver loader already in
`C:/Windows/System32`. VC++ runtime (`VCRUNTIME140.dll`, `MSVCP140.dll`) is
also assumed present (standard on Windows 10/11).

For an installer (tauri bundle), include the five DLLs + whisper-cli.exe as
bundled resources so they land next to `transcribe.exe` in Program Files.

`transcribe` resolves the CLI at runtime as:
1. `current_exe().parent().join("whisper-cli.exe")` (shippable: next to transcribe.exe)
2. `current_exe().parent().join("../../vendor/whisper/whisper-cli.exe")` (dev: repo vendored copy)

The model (`models/ggml-base.bin`) is resolved next to the exe, or two levels
up (project-root `models/` when running from `target/release/`).

If you ever need to rebuild after updating whisper.cpp:
```powershell
cd C:/whisper-vulkan-test/whisper.cpp
git pull
Remove-Item -Recurse -Force build
# then re-run the two cmake commands above
```

## Why this exists

`whisper-rs-sys 0.15` vendors a whisper.cpp snapshot where `vulkan-shaders-gen` writes a 36-byte stub for `topk_nary_search` on some Windows/MSVC+spaces paths, leading to `LNK2019: unresolved external symbol topk_nary_search_f32_len`. That is a real upstream defect in the vendored snapshot, not your setup. Building whisper.cpp standalone at HEAD sidesteps it (the shader is already fixed upstream) and also gives you a 5-10× faster `vulkan` build to test before committing to a Rust-side `whisper-rs` patch or a `[patch.crates-io]` fork.

The `whisper-rs` crate in this project is now CPU-only (the `vulkan` feature was
removed once the subprocess path became the daemon's transcription engine), so
the ordinary `cargo build --release` in the repo (even with the space-containing
`AI Folder` path) works fine — the FileTracker/Vulkan shader-gen problem only
affected the in-process Vulkan build that is no longer used. All build output
lands in the repo's `target/`.
