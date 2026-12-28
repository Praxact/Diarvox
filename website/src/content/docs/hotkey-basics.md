---
title: Dictation hotkey basics
order: 2
---

Use the global hotkey to dictate. Diarvox pastes the transcript at your cursor. Pick one of these modes in Settings:

- **Hold to talk.** Hold the key while you speak, then release it to transcribe.
- **Toggle.** Press once to start, then press again to stop.

With **Restore clipboard after paste** on (the default), Diarvox puts your previous clipboard text back after a confirmed paste, but only when the previous clipboard held text. If the clipboard held something else, or the paste cannot be confirmed, the transcript stays on the clipboard. Turn this option off under **Settings → General**.

The tray status line shows one of Recording, Processing, Idle, or Hotkey error. The floating overlay appears while dictation is active.

## On Linux

The hotkey helper reads keyboard events from `/dev/input/event*`. Your user needs read access to those devices through the `input` group:

```bash
sudo usermod -aG input "$USER"
```

Sign out and back in after running it. The permission is broad because it allows reading keyboard devices; Diarvox uses it only to watch the configured combo and never logs keystrokes. If access is missing, the tray reports `Hotkey needs input-device access. Add your user to the input group and log back in.` A missing helper reads `Hotkey listener is unavailable. Reinstall Diarvox or run the Linux build script.` An unexpected exit reads `Hotkey listener stopped unexpectedly. Restart Diarvox to try again.`

Pasting needs a supported virtual-keyboard tool. Diarvox prefers `wtype` on wlroots Wayland, then `ydotool` when its `ydotoold` daemon is running, then `xdotool` on X11. `xdotool` is not used inside a Wayland session. After an `xdotool` paste, the transcript stays on the clipboard instead of restoring the previous contents; `wtype` and `ydotool` follow the clipboard restore setting above. If no tool is available or the paste command fails, the transcript stays on the clipboard.
