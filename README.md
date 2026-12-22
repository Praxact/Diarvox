<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/header/graph.svg?title=Diarvox&subtitle=Local-first+voice+dictation&mode=dark" />
    <img alt="Diarvox — local-first voice dictation for Windows" src="https://shieldcn.dev/header/graph.svg?title=Diarvox&subtitle=Local-first+voice+dictation+for+Windows&mode=light" />
  </picture>
</p>

<p align="center">
  <a href="#installation"><img alt="platform Windows" src="https://shieldcn.dev/badge/platform-Windows-0078D4?logo=windows11&logoColor=ffffff&variant=secondary.svg" /></a>
  <a href="https://v2.tauri.app"><img alt="shell Tauri v2" src="https://shieldcn.dev/badge/shell-Tauri-v2-24C8DB?logo=tauri&logoColor=ffffff&variant=secondary.svg" /></a>
  <a href="https://react.dev"><img alt="ui React 19" src="https://shieldcn.dev/badge/ui-React-19-61DAFB?logo=react&logoColor=000000&variant=secondary.svg" /></a>
  <a href="https://github.com/ggerganov/whisper.cpp"><img alt="engine whisper.cpp local" src="https://shieldcn.dev/badge/engine-whisper.cpp-local-111111?logo=openai&logoColor=ffffff&variant=secondary.svg" /></a>
  <a href="#privacy-local-first"><img alt="privacy on-device" src="https://shieldcn.dev/badge/privacy-on--device-22c55e?variant=secondary.svg" /></a>
</p>

Hold a hotkey, speak, release — your words land wherever the cursor is. Diarvox runs Whisper **on your own machine**, so dictation works offline and audio never leaves the device.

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

Windows 10/11 x64. Download the latest installer from
[GitHub Releases](https://github.com/Praxact/Diarvox/releases), run it —
per-user install, no admin rights. Grant microphone access on first run.

## Linux

Linux support is in progress. The release workflow publishes AppImage and
`.deb` bundles with `SHA256SUMS` on
[GitHub Releases](https://github.com/Praxact/Diarvox/releases). The native
hotkey listener uses evdev, so it works under both X11 and Wayland; pasting
still depends on the session's virtual-keyboard tool.

Ubuntu 22.04+/Debian 12+ build prerequisites:

```bash
sudo apt update
sudo apt install -y build-essential curl wget file libssl-dev \
  libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev \
  libxdo-dev libasound2-dev
```

Build the evdev helper before running the app:

```bash
npm install
npm run build:linux-key-listener
npx tauri dev
```

Local transcription uses the pinned Linux whisper.cpp binaries under
`vendor/whisper-linux/`: `whisper-cli` is CPU-only and
`whisper-cli-vulkan` adds Vulkan while keeping the CPU backend. The Vulkan
binary requires the system loader and an installed ICD:

```bash
sudo apt install -y libvulkan1 mesa-vulkan-drivers
```

Without a working Vulkan device the GPU self-test fails and Diarvox keeps
using the CPU binary. Cloud providers and LLM cleanup use the same code paths
as Windows; API keys are stored through the Secret Service (GNOME Keyring or
KWallet), and an unavailable keyring produces an actionable error.

The key-listener helper reads `/dev/input/event*`. Add your user to the `input` group and
log out/in before using the hotkey:

```bash
sudo usermod -aG input "$USER"
```

This grants read access to keyboard devices. Diarvox only watches the
configured combo and never logs keystrokes, but the group permission itself is
broad; remove it if you do not want the app to use the global hotkey. Without
it, the tray reports:
`Hotkey needs input-device access. Add your user to the input group and log back in.`

Paste tool support, in priority order:

| Session | Tool | Notes |
|---|---|---|
| wlroots Wayland (Sway, Hyprland, River, Wayfire) | `wtype` | Preferred. |
| Other Wayland | `ydotool` + running `ydotoold` | Install the daemon and enable its service. |
| X11 / XWayland | `xdotool` | Uses `ctrl+v`. |

Without one of these tools, transcription still works and the cleaned text is
left on the clipboard. Diarvox reports:
`no Linux paste tool found. Install wtype (wlroots), ydotool with ydotoold (Wayland), or xdotool (X11).`
A tool that exists but fails reports
`paste with <tool> failed; the transcript is still on the clipboard`.

Meeting capture records the microphone through ALSA and the default output's
monitor for system audio. The AppImage bundles `parec` and `pactl`; the `.deb`
pulls them in through `pulseaudio-utils`. For a source build or a system-tools
setup, install them explicitly:

```bash
sudo apt install -y pulseaudio-utils    # parec, pactl
```

`parec` streams raw PCM from the default sink monitor. Meeting start fails with
an actionable error when `parec`, `pactl`, the default output, or the audio
server is unavailable; it never records a silent system channel. Headless
sessions have no PipeWire/PulseAudio server, so meeting capture requires a
desktop login.

Speaker labels run on Windows x64 and Linux x86_64 through the bundled
NeMo-Speech.cpp 0.3.1 sidecar. The diarization model downloads once from the
Models page; Linux packages include the required sidecar libraries.

Autostart writes `~/.config/autostart/diarvox.desktop` and passes
`--minimized`. A second launch focuses the running instance's settings window,
which is also the fallback when the desktop hides AppIndicator tray icons
(GNOME needs an AppIndicator extension). Linux AppImage and `.deb` downloads
are published on [GitHub Releases](https://github.com/Praxact/Diarvox/releases);
verify them against the release's `SHA256SUMS`.

## Build from source

Requirements: Node 20+, Rust stable, a microphone.

```bash
npm install
npm run dev        # frontend dev server (browser preview; Tauri APIs need the shell)
npm run typecheck  # tsc --noEmit
npm run build      # frontend bundle -> dist/

cargo build --release --manifest-path src-tauri/Cargo.toml  # -> src-tauri/target/release/Diarvox.exe
```

Bundle the engine and installer:

```powershell
.\scripts\bundle-whisper-cli.ps1          # stages whisper-cli + DLLs + models next to the exe
.\scripts\bundle-nemo-sidecar.ps1         # stages nemo-speech sidecar next to the exe
npx tauri build                   # -> src-tauri/target/release/bundle/nsis/Diarvox_0.1.0_x64-setup.exe
```

Models (`models/`, gitignored) download on demand inside the app; only `ggml-base.bin` ships in the installer. `vendor/` (engine binaries) is committed and required to build.

## Tech stack

| Layer | Choice |
|---|---|
| Shell | Tauri v2 (Rust); NSIS on Windows, AppImage/deb on Linux |
| Speech | whisper.cpp CLI (local), OpenAI-compatible audio APIs (cloud) |
| Diarization | Nemotron-3 via NeMo-Speech.cpp sidecar (local, opt-in) |
| Post-processing | Rig-backed cloud LLM or self-hosted OpenAI-compatible endpoint (optional transcript cleanup) |
| Frontend | React 19, Vite, Tailwind, shadcn/ui |
| Audio | cpal capture, symphonia decode, rubato resample |

## Project layout

```
src/                        # React frontend (components/workspace holds the three tabs)
src-tauri/src/              # Rust backend: daemon, hotkey, whisper, nemotron, workspace, settings
src-tauri/target/release/   # build output (ignored): Diarvox.exe + NSIS bundle
vendor/whisper/             # committed whisper engine binaries (Windows)
vendor/whisper-linux/       # committed whisper engine binaries (Linux CPU/Vulkan)
vendor/nemo/                # committed diarization sidecar binaries (Windows)
vendor/nemo-linux/          # committed diarization sidecar and libraries (Linux)
models/                     # downloaded weights (ignored, on-device)
```

## Roadmap

Linux desktop support is in progress (evdev hotkey, paste, autostart, single-instance, meeting system audio, local Whisper CPU/Vulkan, and AppImage/deb packaging are landed; release verification remains). macOS (`.dmg`) is deferred. One installer per OS, engine bundled, models on demand. Dictation-translation hotkey is the next feature candidate.

## Third-party components

* Speech recognition: whisper.cpp ([ggml-org/whisper.cpp](https://github.com/ggerganov/whisper.cpp)).
* Speaker diarization: Nemotron-3-Diarization weights © NVIDIA, licensed under [openmdw-1.1](https://openmdw.ai/license/1-1/), via the [NeMo-Speech.cpp](https://github.com/NVIDIA/NeMo-Speech.cpp) runtime (Apache-2.0). Full license texts ship with the app under `vendor/nemo/` and `vendor/nemo-linux/`.
* Linux system-audio capture: uses `parec` and `pactl` from PulseAudio (LGPL-2.1+). The AppImage bundles the tools; the `.deb` depends on `pulseaudio-utils`.
