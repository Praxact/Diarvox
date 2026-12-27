---
title: System requirements
order: 1
---

Diarvox runs on **Windows 10 or 11, 64-bit**, or **Ubuntu 22.04+/Debian 12+**, with a working microphone. No Diarvox account is required. Local transcription works offline after a model is installed. Cloud transcription requires an internet connection and an API key from the provider you choose.

The Windows installer sets up per user, so you do not need admin rights. Windows will ask for microphone access the first time you run it. On Linux, use the AppImage or `.deb` package and grant microphone access through your desktop's privacy settings.

Three Linux features need extra setup:

- **Global hotkey:** the hotkey helper reads keyboard events through `/dev/input`. Add your user to the `input` group with `sudo usermod -aG input "$USER"`, then sign out and back in.
- **Pasting:** install a virtual-keyboard tool for your session: `wtype` on wlroots Wayland (for example Sway, Hyprland, River, or Wayfire), `ydotool` with its `ydotoold` daemon on other Wayland sessions, or `xdotool` on X11. Without one, Diarvox leaves the transcript on your clipboard.
- **Cloud API keys:** a running Secret Service such as GNOME Keyring or KWallet is required.

Speaker labeling is available on Windows x64 and Linux x86_64. System-audio capture uses `parec` and `pactl` from the PulseAudio utilities: the AppImage bundles them, the `.deb` installs them, and PipeWire desktops expose them through `pipewire-pulse`.
