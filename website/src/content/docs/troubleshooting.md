---
title: Troubleshooting
order: 7
---

**Nothing happens when I press the hotkey.** Check that OffRecord is running (tray icon), that the hotkey in settings matches what you press, and that no other app has grabbed the same shortcut.

**No text appears after dictating.** Confirm microphone access was granted in Windows privacy settings, and that the correct input device is selected. Try the test dictation in settings to isolate the problem.

**Transcription is slow.** A larger model may be too heavy for the machine — drop to a smaller one. The app probes for Vulkan GPU acceleration at startup and falls back to CPU automatically.

**A file import failed.** Re-queue it with per-item retry from the Workspace; transient decode or download hiccups usually clear on a second attempt.
