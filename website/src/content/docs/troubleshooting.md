---
title: Troubleshooting
order: 7
---

**The hotkey does nothing.** Check that OffRecord is actually running by looking for the tray icon, that the shortcut in settings matches what you are pressing, and that another app has not claimed the same combination.

**No text appears.** Confirm microphone access was allowed in the Windows privacy settings, and that the right input device is selected. The test dictation in settings narrows it down from there.

**Transcription is slow.** The model is probably too large for the machine. Step down to a smaller one. OffRecord checks for Vulkan acceleration at startup and falls back to the CPU on its own.

**A file import failed.** Retry that one item from the Workspace. Decode and download hiccups usually clear on a second attempt.
