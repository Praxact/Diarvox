# Linux preview release notes

**Status: draft, not published.** These notes are ready for the first Linux
release after the GitHub Actions workflow and the clean-VM checks in
[`linux-release.md`](linux-release.md) pass. Do not add them to the website
changelog or publish artifacts before then.

## Target support

- Ubuntu 22.04 LTS, Ubuntu 24.04 LTS, Debian 12, and Fedora 40+ on x86-64.
- X11 and XWayland are the primary desktop targets.
- Wayland-native GNOME and KDE are supported on a best-effort basis; the evdev
  hotkey and paste tools have desktop-specific limitations listed below.
- The AppImage is the portable option. The `.deb` is for Debian-derived
  distributions; Fedora users should use the AppImage in this release.

## What is included

- Global hold-to-talk and toggle dictation through the evdev key listener.
- Paste through `wtype` (wlroots), `ydotool` with `ydotoold` (other Wayland
  sessions), or `xdotool` (X11/XWayland), with clipboard fallback.
- Autostart through `~/.config/autostart/diarvox.desktop`, plus single-instance
  behavior that focuses the existing settings window.
- Local Whisper through the bundled CPU binary, with the Vulkan binary used
  when a working Vulkan device is available and CPU fallback otherwise.
- Cloud speech providers and optional LLM cleanup. API keys use the Secret
  Service (GNOME Keyring or KWallet).
- Meeting capture from the microphone and the default output monitor through
  `parec`, with the bundled PipeWire helper as fallback.
- AppImage and `.deb` downloads with SHA-256 checksums on the website.

## Known limitations

- Speaker labeling (diarization) is unavailable on Linux in this release. The
  Models page reports it as unsupported instead of downloading a Windows-only
  sidecar.
- The key listener needs read access to `/dev/input/event*`. Add the user to the
  `input` group and log out/in. Without it, the tray shows an actionable error.
- Native Wayland sessions cannot reliably observe global key-up events or paste
  into every application. Use the documented paste tool for the session, or
  XWayland when the desktop supports it.
- System-audio capture requires PipeWire at runtime. The helper links against
  the system PipeWire libraries; they are not bundled inside the AppImage.
- Cloud keys require a running Secret Service. Headless sessions and desktops
  without GNOME Keyring or KWallet cannot store keys.
- Vulkan transcription requires a working Vulkan loader and ICD. Without one,
  Diarvox uses the CPU binary.
- This release has no automatic updater. Download and install the next AppImage
  or `.deb` manually.

## Verification before publishing

Run these checks before turning this draft into a changelog entry:

1. The **Linux build** GitHub Actions workflow passes on a clean branch and
   uploads `diarvox-linux-x64`.
2. The AppImage launches on a clean Ubuntu 22.04 VM with a microphone, an
   `input`-group user, and a supported paste tool.
3. The `.deb` installs, launches, and uninstalls cleanly on Ubuntu 22.04.
4. The same install/launch/dictation checks pass on Ubuntu 24.04, Debian 12,
   and Fedora 40+ with X11/XWayland.
5. Wayland-native GNOME and KDE checks document hotkey, paste, tray, overlay,
   and `/dev/input` permission behavior.
6. Secret Service key storage works on GNOME and KDE, and no key falls back to
   plaintext when the keyring is unavailable.
7. `SHA256SUMS` matches the staged AppImage and `.deb`.
8. The website Linux links resolve to the published files.

## Changelog-ready entry

Copy this block into `website/src/content/changelog/` only after all checks
above pass. Set the version to the released version and the date to the publish
date.

```markdown
---
version: 0.1.1
date: "YYYY-MM-DD"
---

# First Linux release

- Diarvox now ships an AppImage and a Debian package for x86-64 Linux.
- Dictate with a global evdev hotkey, or paste through wtype, ydotool, or
  xdotool with a clipboard fallback.
- Local Whisper runs on the bundled CPU binary and uses Vulkan when a working
  device is available.
- Meeting capture records the microphone and the default output monitor, with
  PipeWire fallback.
- Cloud speech and LLM cleanup store keys in the Secret Service.
- Speaker labeling is not available on Linux in this release.
- X11 and XWayland are the primary targets; Wayland-native GNOME and KDE are
  best-effort. See the Linux release notes for desktop-specific limitations.
```
