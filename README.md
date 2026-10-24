<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/header/graph.svg?title=OffRecord&subtitle=Local-first+voice+dictation&mode=dark" />
    <img alt="OffRecord — local-first voice dictation for Windows" src="https://shieldcn.dev/header/graph.svg?title=OffRecord&subtitle=Local-first+voice+dictation+for+Windows&mode=light" />
  </picture>
</p>

<p align="center">
  <a href="#installation"><img alt="platform Windows" src="https://shieldcn.dev/badge/platform-Windows-0078D4?logo=windows11&logoColor=ffffff&variant=secondary.svg" /></a>
  <a href="https://v2.tauri.app"><img alt="shell Tauri v2" src="https://shieldcn.dev/badge/shell-Tauri-v2-24C8DB?logo=tauri&logoColor=ffffff&variant=secondary.svg" /></a>
  <a href="https://react.dev"><img alt="ui React 19" src="https://shieldcn.dev/badge/ui-React-19-61DAFB?logo=react&logoColor=000000&variant=secondary.svg" /></a>
  <a href="https://github.com/ggerganov/whisper.cpp"><img alt="engine whisper.cpp local" src="https://shieldcn.dev/badge/engine-whisper.cpp-local-111111?logo=openai&logoColor=ffffff&variant=secondary.svg" /></a>
  <a href="#privacy-local-first"><img alt="privacy on-device" src="https://shieldcn.dev/badge/privacy-on--device-22c55e?variant=secondary.svg" /></a>
</p>

Hold a hotkey, speak, release — your words land wherever the cursor is. OffRecord runs Whisper **on your own machine**, so dictation works offline and audio never leaves the device.

## Features

**Dictate anywhere**
- Global hotkey with hold-to-talk and toggle modes, clipboard restore, and auto-paste at the cursor
- Live overlay visualizer, system tray with status tooltip, launch at startup, single instance

**Workspace transcription**
- **From file** — staged batch queue (drag & drop or browse), sequential transcribe with per-chunk progress, per-item retry, remove, and clear-completed
- **Record** — mic capture with live waveform, pause/resume, one-shot transcribe
- **From URL** — batch link queue with per-item status, results, retry, and clear-completed
- **Speaker labels** (opt-in, Models page) — meeting recordings get `Speaker 1:` / `Speaker 2:` lines via on-device diarization, with labels-only retry

**Engines**
- Local Whisper (`whisper.cpp`, Vulkan GPU with CPU fallback and self-test probe) with in-app model downloads
- Cloud providers with your own key (Groq, OpenAI, OpenRouter), plus a local-only lockdown flag
- History with export/clear, readiness checks, and test dictation

## Privacy — local first

Dictation audio is captured, transcribed, and pasted locally. Nothing is uploaded unless you explicitly pick a cloud provider and supply its key. No account, no telemetry.

## Installation

Windows 10/11 x64. Download `OffRecord_0.1.0_x64-setup.exe` (from `src-tauri/target/release/bundle/nsis/` after a bundle build), run it — per-user install, no admin rights. Grant microphone access on first run.

## Build from source

Requirements: Node 20+, Rust stable, a microphone.

```bash
npm install
npm run dev        # frontend dev server (browser preview; Tauri APIs need the shell)
npm run typecheck  # tsc --noEmit
npm run build      # frontend bundle -> dist/

cargo build --release --manifest-path src-tauri/Cargo.toml  # -> src-tauri/target/release/OffRecord.exe
```

Bundle the engine and installer:

```powershell
.\scripts\bundle-whisper-cli.ps1          # stages whisper-cli + DLLs + models next to the exe
.\scripts\bundle-nemo-sidecar.ps1         # stages nemo-speech sidecar next to the exe
npx tauri build                   # -> src-tauri/target/release/bundle/nsis/OffRecord_0.1.0_x64-setup.exe
```

Models (`models/`, gitignored) download on demand inside the app; only `ggml-base.bin` ships in the installer. `vendor/` (engine binaries) is committed and required to build.

## Tech stack

| Layer | Choice |
|---|---|
| Shell | Tauri v2 (Rust), NSIS installer |
| Speech | whisper.cpp CLI (local), OpenAI-compatible audio APIs (cloud) |
| Diarization | Nemotron-3 via NeMo-Speech.cpp sidecar (local, opt-in) |
| Post-processing | Rig-backed cloud LLM or self-hosted OpenAI-compatible endpoint (optional transcript cleanup) |
| Frontend | React 19, Vite, Tailwind, shadcn/ui |
| Audio | cpal capture, symphonia decode, rubato resample |

## Project layout

```
src/                        # React frontend (components/workspace holds the three tabs)
src-tauri/src/              # Rust backend: daemon, hotkey, whisper, nemotron, workspace, settings
src-tauri/target/release/   # build output (ignored): OffRecord.exe + NSIS bundle
vendor/whisper/             # committed whisper engine binaries (Windows)
vendor/nemo/                # committed diarization sidecar binaries (Windows)
models/                     # downloaded weights (ignored, on-device)
```

## Roadmap

macOS (`.dmg`) and Linux (AppImage/deb/rpm) ports are designed and deferred until Windows validation — one installer per OS, engine bundled, models on demand. Dictation-translation hotkey is the next feature candidate.

## Third-party components

* Speech recognition: whisper.cpp ([ggml-org/whisper.cpp](https://github.com/ggerganov/whisper.cpp)).
* Speaker diarization: Nemotron-3-Diarization weights © NVIDIA, licensed under [openmdw-1.1](https://openmdw.ai/license/1-1/), via the [NeMo-Speech.cpp](https://github.com/NVIDIA/NeMo-Speech.cpp) runtime (Apache-2.0). Full license texts ship with the app under `vendor/nemo/`.
