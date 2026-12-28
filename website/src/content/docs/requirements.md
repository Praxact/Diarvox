---
title: System requirements
order: 1
---

Diarvox runs on **Windows 10 or 11, 64-bit**, or **Ubuntu 22.04+/Debian 12+**, with a working microphone. No Diarvox account is required. Local transcription works offline after a model is installed. Cloud transcription requires an internet connection and an API key from the provider you choose.

The Windows installer sets up per user, so you do not need admin rights. Windows will ask for microphone access the first time you run it.

## Linux setup

Use the AppImage or `.deb` package and grant microphone access through your desktop's privacy settings. Linux needs extra pieces for these features:

- **Global hotkey:** the bundled `linux-key-listener` helper reads `/dev/input/event*`. Add your user to the `input` group with `sudo usermod -aG input "$USER"`, then sign out and back in. The group gives read access to keyboard devices; Diarvox uses it only to watch the configured hotkey and never logs keystrokes. If access is missing, the tray reports `Hotkey needs input-device access. Add your user to the input group and log back in.`
- **Pasting:** install a virtual-keyboard tool on `PATH`. Diarvox prefers `wtype` on wlroots Wayland (Sway, Hyprland, River, Wayfire, labwc, dwl), then `ydotool` when a `ydotoold` daemon is running, then `xdotool` on X11 only. `xdotool` is not used inside a Wayland session. Without a working tool, Diarvox leaves the transcript on your clipboard.
- **Cloud API keys:** saving or reading a cloud API key needs a running Secret Service, such as GNOME Keyring or KWallet. Local Whisper and self-hosted LLM Cleanup do not need it.
- **Meeting system audio:** Meeting capture records the default output's monitor with `parec` and resolves the sink through `pactl` or `wpctl`. The AppImage bundles `parec` and `pactl`; the `.deb` depends on `pulseaudio-utils`. For a source build or a system without them, run `sudo apt install pulseaudio-utils`. PipeWire desktops normally provide them through `pipewire-pulse`. If `parec`, the default output, or the audio server is missing, meeting capture fails at start with an error instead of recording a silent system channel. Headless sessions without PipeWire or PulseAudio cannot capture system audio.

Speaker labeling is available on Windows x64 and Linux x86_64.
