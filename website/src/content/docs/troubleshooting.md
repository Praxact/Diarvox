---
title: Troubleshooting
order: 8
---

**The hotkey does nothing.** Make sure Diarvox is running; check the tray icon and its status line. Confirm the hotkey in Settings matches the keys you press. Another app may already be using it. On Linux, the hotkey helper needs read access to `/dev/input`: run `sudo usermod -aG input "$USER"`, then sign out and back in.

**No text appears.** Check microphone access in Windows privacy settings and confirm Diarvox is using the right input device. On the Dashboard, run **Test dictation (3s)** to narrow down the problem. On Linux, pasting also needs a supported virtual-keyboard tool: `wtype` on wlroots Wayland, `ydotool` with `ydotoold` on other Wayland sessions, or `xdotool` on X11. If pasting fails, the transcript stays on the clipboard.

**Transcription is slow.** Try a smaller model. Diarvox uses Vulkan acceleration when available and falls back to the CPU otherwise; CPU transcription can take longer.

**A file import failed.** Retry the item in the Workspace. If it fails again, check that the file format is supported or that the link is still available.
