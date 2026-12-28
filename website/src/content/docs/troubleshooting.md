---
title: Troubleshooting
order: 8
---

**The hotkey does nothing.** Make sure Diarvox is running; check the tray icon and its status line. Confirm the hotkey in Settings matches the keys you press. Another app may already be using it. On Linux, the hotkey helper needs read access to `/dev/input`: run `sudo usermod -aG input "$USER"`, then sign out and back in.

**No text appears.** Check microphone access in Windows privacy settings and confirm Diarvox is using the right input device. On the Dashboard, run **Test dictation (3s)** to narrow down the problem. On Linux, pasting also needs a supported virtual-keyboard tool: `wtype` on wlroots Wayland, `ydotool` with `ydotoold` on other Wayland sessions, or `xdotool` on X11. If pasting fails, the transcript stays on the clipboard.

**Transcription is slow.** Try a smaller model. Diarvox uses Vulkan acceleration when available and falls back to the CPU otherwise; CPU transcription can take longer.

**A file import failed.** Retry the item in the Workspace. If it fails again, check that the file format is supported or that the link is still available.

**Windows warns about the installer.** The Windows installer is currently unsigned, so SmartScreen may show "Windows protected your PC" with an unknown publisher. Download the installer from the [GitHub Releases](https://github.com/Praxact/Diarvox/releases) page, then compare its hash with the matching line in `SHA256SUMS` from the same release. In PowerShell, run the following in the folder where you saved the installer:

```powershell
Get-FileHash .\Diarvox_*_x64-setup.exe -Algorithm SHA256
```

If the hash matches, open **More info** on the SmartScreen prompt and choose **Run anyway**. If it does not match, delete the file and download it again. Do not bypass the warning for a file from another source.

**A cloud API key cannot be saved on Linux.** Diarvox stores keys in the Secret Service, so start or unlock GNOME Keyring or KWallet and try again. When no Secret Service is running, the error names that requirement. Local Whisper transcription does not need a keyring.
