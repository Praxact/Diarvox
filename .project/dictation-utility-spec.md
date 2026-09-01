# Local Dictation Utility — Spec Document

## 1. Goal

Turn the existing batch pipeline (`transcribe`: WAV file → Whisper → Qwen cleanup → stdout) into a
system-wide, hotkey-driven dictation tool for Windows, modeled on Wispr Flow:

- Press and hold a global hotkey anywhere on the OS.
- Speak while held.
- Release → transcribed, cleaned text is inserted at the current cursor, in whatever app has focus.
- Fully local/offline inference (no cloud round-trip), target latency ~2-4s after release for a
  short utterance.

This is a rewrite of the *runtime shape* of the existing code, not the inference logic. Whisper and
Qwen loading/decoding stays conceptually the same; what changes is when models load, how audio
arrives, and what happens to the output text.

---

## 2. High-Level Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                         main.rs (daemon)                     │
│                                                                │
│  startup: load Whisper ctx + Qwen model ONCE, hold in memory  │
│                                                                │
│  ┌───────────────┐   key-down    ┌─────────────────────────┐ │
│  │ keyboard hook  │ ───────────► │ audio capture (cpal)     │ │
│  │ (WH_KEYBOARD_LL)│  key-up     │ start/stop, buffer f32   │ │
│  └───────────────┘ ───────────► └───────────┬─────────────┘ │
│                                              │ samples        │
│                                              ▼                │
│                                   ┌─────────────────────────┐ │
│                                   │ Whisper (warm, in-mem)  │ │
│                                   └───────────┬─────────────┘ │
│                                              │ raw text       │
│                                              ▼                │
│                                   ┌─────────────────────────┐ │
│                                   │ Qwen cleanup (warm)      │ │
│                                   └───────────┬─────────────┘ │
│                                              │ clean text     │
│                                              ▼                │
│                                   ┌─────────────────────────┐ │
│                                   │ inject at cursor          │ │
│                                   │ (clipboard + Ctrl+V, or   │ │
│                                   │  simulated keystrokes)    │ │
│                                   └─────────────────────────┘ │
│                                                                │
│  optional: tray icon + overlay bubble showing waveform/status  │
└─────────────────────────────────────────────────────────────┘
```

Key shift from current code: **models load once at process start**, not per-request. The daemon
runs indefinitely; a hotkey event is what triggers one pass through the pipeline.

---

## 3. Subsystems

### 3.1 Global hotkey (press-and-hold detection)

- `RegisterHotKey` (Win32) only fires on a completed press — it can't distinguish "held down" from
  "tapped," and doesn't give you a release event. **Not sufficient** for this use case.
- Need a **low-level keyboard hook**: `SetWindowsHookExW(WH_KEYBOARD_LL, ...)` via the `windows`
  crate. This receives raw key-down (`WM_KEYDOWN`) and key-up (`WM_KEYUP`) events system-wide.
- Track state of your chosen combo (e.g. `Ctrl+Win`, matching Wispr Flow's default) manually:
  - Both keys down and not already "recording" → start capture.
  - Either key released while "recording" → stop capture, kick off pipeline.
- Hook callback must be **fast and non-blocking** — do not run inference inside it. It should only
  flip an `AtomicBool`/send a channel message; a separate worker does the actual work.
- Requires a live Win32 message loop (`GetMessage`/`DispatchMessage`) on the thread that installed
  the hook — this needs its own dedicated OS thread, since `tokio` won't pump Win32 messages for you.

**Crate:** `windows` (official Microsoft crate, raw bindings) — more control than higher-level hotkey
crates, which often only support the fire-once `RegisterHotKey` semantics you don't want here.

### 3.2 Audio capture

- Replace `hound::WavReader` (reads a pre-existing file) with **live microphone capture**.
- **Crate:** `cpal` — cross-platform, but on Windows uses WASAPI under the hood.
- On key-down: open an input stream, resample/convert to 16kHz mono f32 as samples arrive (or
  buffer raw and resample once at key-up — simpler to reason about, slightly higher latency).
- On key-up: stop the stream, hand the buffered `Vec<f32>` directly to `transcribe_with_whisper` —
  no WAV file round-trip needed. `hound` becomes unnecessary for the live path (may keep for
  tests/debug dumps).
- **Resampling:** if the mic's native input rate isn't 16kHz (common — many devices default to
  44.1/48kHz), you need to resample before handing samples to Whisper. Use `rubato` for this;
  the current code's "hard fail on non-16kHz" behavior (fine for a batch CLI reading a fixed WAV)
  is the wrong choice here — real-time input must be converted, not rejected.

### 3.3 Warm inference

- **Whisper:** `WhisperContext` load happens once at daemon startup, held in an `Arc`. Each
  dictation reuses the same context; a fresh `state = ctx.create_state()` per utterance is cheap
  and keeps utterances independent (matches current code's per-call state creation — keep this
  part as-is, just don't reload `WhisperContext` itself).
- **Qwen:** `run_qwen_cleaner_with_config` currently reloads config/tokenizer/weights from disk on
  every call — this is the single biggest latency cost to remove. Refactor so `Api`, tokenizer,
  and `Qwen2` model + `VarBuilder` are constructed once at startup and held (behind a `Mutex`,
  since candle model state / KV cache isn't `Sync` for concurrent calls — you don't need
  concurrency here anyway, dictation is inherently one-at-a-time).
- Both loads happen on a background thread at daemon startup so the tray icon/hotkey hook can come
  up immediately while models are still loading (show a "loading..." tray state).

### 3.4 Text injection

Two viable approaches, in order of recommendation:

1. **Clipboard + simulated paste** (what most dictation tools, including Wispr Flow, actually do):
   - `arboard` to set clipboard content to the cleaned text.
   - `enigo` (or raw `SendInput` via `windows`) to simulate `Ctrl+V`.
   - Fast regardless of text length; works in nearly every Windows app (Notion, Slack, VS Code,
     Chrome, Word) since paste is universally supported.
   - Caveat: clobbers the user's existing clipboard content — should save and restore the previous
     clipboard value after paste (with a short delay) so you don't silently wipe what they had
     copied.

2. **Simulated keystrokes** (type character-by-character via `enigo`):
   - No clipboard side effects.
   - Slower for long output, and some apps handle rapid synthetic keystrokes poorly (dropped
     chars in certain Electron apps, for instance).
   - Useful as a fallback for apps where paste doesn't behave as expected (rare, but exists).

**Recommendation:** implement clipboard+paste first (matches your reference tool's behavior and is
simplest to get right); keep keystroke simulation as an optional fallback mode.

### 3.5 UI layer: Tauri + Vite

Recommended over hand-rolled `tray-icon`/`winit`, since the backend is already pure Rust and Tauri
gives you a native shell around it with minimal overhead:

- **Tray icon + menu:** built into Tauri (`tauri::tray`) — idle/recording/processing icon states,
  right-click menu for settings/quit. Replaces the standalone `tray-icon` crate from the earlier
  draft.
- **Settings window:** a Vite-bundled frontend (React/Svelte/Vue — pick based on familiarity) for
  hotkey rebind, language lock, startup toggle, mic device selection. Talks to the Rust backend via
  Tauri's `invoke`/event system, not HTTP.
- **Recording overlay:** a small always-on-top, transparent, borderless Tauri window shown on
  key-down and dismissed on key-up/after insertion — Tauri supports this window configuration
  directly, no need for manual `winit` setup.
- **Architecture note:** the hotkey hook, `cpal` audio capture, and Whisper/Qwen inference still
  run as native Rust in Tauri's backend process (or a Rust sidecar binary Tauri spawns) — none of
  that moves into the webview/JS layer. Tauri only replaces the "how does the user see/configure
  this thing" surface from the earlier draft, not the core pipeline.
- Overlay and tray remain the most skippable pieces for a functional v1 if you want to get the
  hotkey→transcribe→paste loop working headless first, then layer the Tauri shell on top.

---

## 4. Updated Dependency Set

Additions to `Cargo.toml` beyond what you already have:

| Crate | Purpose |
|---|---|
| `windows` | Low-level keyboard hook, SendInput, Win32 message loop |
| `cpal` | Live microphone capture |
| `rubato` | Resample mic input to 16kHz mono for Whisper |
| `arboard` | Clipboard read/write |
| `enigo` | Simulated keystrokes (Ctrl+V, or raw typing fallback) |
| `tauri` | Tray icon, settings window, overlay window, native shell around the Rust backend |
| `single-instance` (or manual `CreateMutexW`) | Enforce one running daemon instance |
| `parking_lot` (optional) | Faster `Mutex` for the shared model state, if contention matters |

Frontend (in the Tauri app's `src/` via Vite): standard `vite` + framework of choice (React/Svelte/
Vue) for the settings UI. No separate `tray-icon`/`winit` needed once Tauri is in the stack.

Likely removable/reduced role: `hound` (only needed if you keep a "transcribe this WAV file" debug
mode alongside live dictation).

---

## 5. Data Flow Changes to Existing Code

| Current (`transcribe`) | New (`dictation-daemon`) |
|---|---|
| `main()` runs once, exits | `main()` starts daemon, runs until quit |
| Reads `input.wav` from disk | Captures live audio via `cpal` on hotkey hold |
| `transcribe_with_whisper` creates fresh `WhisperContext` implicitly via caller each run | `WhisperContext` created once at startup, reused per utterance |
| `run_qwen_cleaner_with_config` reloads model/tokenizer/config from disk every call | Model/tokenizer loaded once at startup, held behind `Mutex`, reused |
| Output: `println!` to stdout | Output: clipboard set + simulated paste at cursor |
| Trigger: process invocation | Trigger: global hotkey hold/release event |

Your existing `build_chatml_prompt`, `qwen_dtype`, and the token-generation loop in
`run_qwen_cleaner_with_config` are reusable close to as-is — the refactor is about **where models
live** (startup vs. per-call) and **what feeds in / where output goes**, not the inference logic
itself.

---

## 6. Suggested Build Order

1. **Refactor for warm models** — split model loading out of `run_qwen_cleaner_with_config` into a
   startup step; same for `WhisperContext`. Verify via a simple loop that calls the pipeline twice
   in one process run without reloading, confirming latency drops on the second call.
2. **Swap file input for `cpal` capture**, still triggered by a manual "press Enter to start/stop"
   console prompt (no hotkey yet) — isolates audio capture correctness before adding Win32
   complexity.
3. **Add the low-level keyboard hook**, replacing the Enter-key trigger with real hold/release
   detection on your chosen combo.
4. **Add clipboard+paste injection**, replacing the `println!` output.
5. **Add tray icon** for basic status/quit, since a console-window-only daemon is awkward to live
   with day to day.
6. **(Optional) Add the recording overlay** for visual parity with Wispr Flow.
7. **Polish:** settings for hotkey combo, language lock vs. auto-detect, dtype, mic device
   selection; persist previous clipboard content across paste; startup-on-boot registration.

Each step is independently testable and keeps the daemon runnable throughout, rather than one large
rewrite before anything works end-to-end.

---

## 7. Decisions

- **Hotkey combo:** `Ctrl+Win` by default, user-configurable in settings. Settings UI needs a
  "press your new combo" capture control that records raw key-down events (not a text field) —
  reuses the same low-level hook, just in a temporary "listening for rebind" mode.
- **Language handling:** auto-detect by default (`language: None` in `transcribe_with_whisper`,
  already supported by the existing code), overridable to a locked language code in settings —
  persisted and passed through as `Some("es")` etc. on subsequent runs.
- **Clipboard restore:** restore the user's prior clipboard content after paste, matching Wispr
  Flow's non-destructive behavior. Sequence: read+save current clipboard → set clipboard to
  cleaned text → simulate `Ctrl+V` → short delay (~200-300ms, enough for the target app to consume
  the paste) → restore original clipboard content. Needs `arboard` to support saving whatever
  content type was previously there (plain text is the common case; images/rich formats can be
  skipped for v1 — just don't restore if the original wasn't plain text you can read back safely).
- **Startup behavior:** launch at login, matching Wispr Flow. On Windows, register via the
  `HKCU\...\Run` registry key (simplest, no admin rights needed) rather than a Scheduled Task.
  Should be toggleable in settings, and the daemon should support a `--minimized`/`--tray` launch
  flag so a login-triggered start doesn't flash a window.
- **Single-instance enforcement:** same as Wispr Flow — only one copy running at a time. Implement
  with a named OS mutex (`CreateMutexW` with a fixed app-specific name via the `windows` crate) or
  the `single-instance` crate: on startup, check if the mutex/lock already exists; if so, either
  exit immediately or (nicer) signal the existing instance to focus its settings window, then exit.
  This also matters for the global hotkey hook and the mic device — two instances would otherwise
  double-register the hook and fight over the audio device.
