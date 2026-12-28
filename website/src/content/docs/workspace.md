---
title: Transcribing files, recordings, and links
order: 5
---

The Workspace has three tabs:

- **From file.** Drag in or browse for audio and video files (WAV, MP3, M4A, OGG, MP4, AAC, FLAC). Files run one at a time with per-item progress. Turn on **Speaker labels** for an item before it starts if you want labels. Retry or remove an item, or clear the finished ones.
- **Record.** Record from your mic, pause if you need to, then transcribe the recording. **Save recording** is optional and off by default; it keeps a mono WAV that can be played from History.
- **From URL.** Paste direct links to audio or video files into the URL queue. This is for direct media file URLs, not arbitrary web pages or streaming links. Links also run one at a time, and each has its own **Speaker labels** switch.

Choose Local or a cloud provider in Settings; that provider is used for dictation, Workspace transcription, and Meeting capture. Cloud mode sends audio to the selected provider. The file and URL queues can run alongside each other, and both keep running when you switch tabs or pages, so you can start a batch and get on with something else.

## History and local data

Finished transcriptions are added to History. History keeps the newest 100 entries. When a new entry pushes the list past that limit, the oldest entry is removed and its saved recording, if any, is deleted with it. In History, **Clear history** removes every entry and any saved recording linked from an entry. It does not remove settings, downloaded models, or saved API keys.

Diarvox keeps its user data in one folder per platform:

- **Windows:** `%APPDATA%\Diarvox` holds `settings.json`, `history.json`, `recordings\`, downloaded models, and the LLM provider catalog cache.
- **Linux:** `$XDG_DATA_HOME/Diarvox` (usually `~/.local/share/Diarvox`) holds the same files.

The Windows installer is per-user and installs to `%LOCALAPPDATA%\Diarvox`. Uninstalling removes the program files and shortcuts. The uninstaller's **Delete the application data** checkbox removes the identifier-named folders `%APPDATA%\com.diarvox.app` and `%LOCALAPPDATA%\com.diarvox.app`, not `%APPDATA%\Diarvox`. Delete `%APPDATA%\Diarvox` yourself after uninstalling to remove settings, history, saved recordings, and downloaded models.

On Linux, remove the AppImage file or uninstall the `.deb` package with your package manager. Then delete `$XDG_DATA_HOME/Diarvox` (or `~/.local/share/Diarvox`) to remove settings, history, saved recordings, and models. If you enabled launch at startup, also delete `~/.config/autostart/diarvox.desktop`.

Saved API keys are not stored in these folders. They stay in Windows Credential Manager or Linux Secret Service until you remove them in **Settings → Models** with **Remove key** or delete them in your system keychain.
