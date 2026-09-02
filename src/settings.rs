//! Persisted dictation settings — spec §7.
//!
//! Stored as JSON in `%APPDATA%\LocalDictation\settings.json`. Mirrors the
//! frontend `DictationSettings` shape (`src/ui/src/components/settings/settings.tsx`).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_initial_prompt() -> String {
    // Empty = no prompt. A prompt that looks like instructions ("Transcribe clearly...")
    // gets echoed verbatim by whisper on short/noisy clips — that's the hallucination
    // you just hit. Leave empty by default; set a domain hint like "knife sharpening, kitchen"
    // in Settings only if you want to bias toward that vocabulary.
    String::new()
}

fn default_whisper_model() -> String {
    "ggml-base.en.bin".into()
}

fn default_provider() -> String {
    "local".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DictationSettings {
    /// Human-readable combo, e.g. "Ctrl+Win" or "Ctrl+Alt+Space".
    pub hotkey: String,
    /// ISO-639-1 code like "en". Locked to "en" for now; "auto" migrates to "en".
    pub language: String,
    /// cpal device name; None = system default.
    pub mic_device_id: Option<String>,
    /// "f32" | "f16" | "bf16" — applied on next model load.
    pub dtype: String,
    /// Register HKCU\...\Run for launch-at-login.
    pub launch_at_startup: bool,
    /// Restore prior clipboard after paste.
    pub restore_clipboard: bool,
    /// Max generated tokens for Qwen cleanup.
    pub max_tokens: usize,
    /// Overlay wave color (hex).
    pub visualizer_color: String,
    /// Overlay background color (hex).
    pub visualizer_background: String,
    /// Initial prompt hint for whisper (domain bias). Empty = no prompt.
    #[serde(default = "default_initial_prompt")]
    pub initial_prompt: String,
    /// Whisper model filename under `models/` (e.g. `ggml-base.en.bin`).
    #[serde(default = "default_whisper_model")]
    pub whisper_model: String,
    /// Whisper provider: "local" | "groq" | "openai" | "openrouter"
    #[serde(default = "default_provider")]
    pub whisper_provider: String,
}

impl Default for DictationSettings {
    fn default() -> Self {
        Self {
            hotkey: "Ctrl+Alt".into(), // was Ctrl+Win — Win is swallowed by Start menu, causing stuck overlay
            language: "en".into(),
            mic_device_id: None,
            dtype: "f32".into(),
            launch_at_startup: false,
            restore_clipboard: true,
            max_tokens: 256,
            visualizer_color: "#E67E22".into(),
            visualizer_background: "#050507".into(),
            initial_prompt: default_initial_prompt(),
            whisper_model: default_whisper_model(),
            whisper_provider: default_provider(),
        }
    }
}

impl DictationSettings {
    fn path() -> Result<PathBuf> {
        let base = std::env::var("APPDATA").context("APPDATA not set")?;
        let dir = PathBuf::from(base).join("LocalDictation");
        std::fs::create_dir_all(&dir).context("failed to create LocalDictation dir")?;
        Ok(dir.join("settings.json"))
    }

    /// Loads settings from disk, falling back to defaults on any error.
    /// Migrates old `Ctrl+Win` (which leaves overlay stuck due to Start menu swallowing Win-up)
    /// to `Ctrl+Alt` automatically, and `auto` language to `en` (locked to English for now).
    pub fn load() -> Self {
        let Ok(path) = Self::path() else {
            return Self::default();
        };
        let mut settings = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        let mut needs_save = false;
        if settings.hotkey == "Ctrl+Win" {
            settings.hotkey = "Ctrl+Alt".into();
            needs_save = true;
        }
        if settings.language == "auto" {
            settings.language = "en".into();
            needs_save = true;
        }
        // Migrate the bad default prompt that echoed verbatim as the transcript
        // ("Transcribe clearly..." is instructions, not a transcript example — whisper
        // hallucinates it). Clear it so the daemon runs with no prompt again.
        const BAD_PROMPT: &str =
            "The user is dictating in English. Transcribe clearly with proper punctuation.";
        if settings.initial_prompt == BAD_PROMPT {
            settings.initial_prompt.clear();
            needs_save = true;
        }
        if needs_save {
            let _ = settings.save();
        }
        settings
    }

/// Persists settings to disk. Writes to a temp file first, then swaps it in,
/// so a crash mid-write can't leave a truncated/corrupt settings.json.
pub fn save(&self) -> Result<()> {
    let path = Self::path()?;
    let json = serde_json::to_string_pretty(self).context("failed to serialize settings")?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).context("failed to write settings.tmp")?;
    // Windows `rename` won't overwrite an existing file, so remove first
    // (best-effort — a missing file is recoverable, a corrupt one is not).
    let _ = std::fs::remove_file(&path);
    std::fs::rename(&tmp, &path).context("failed to swap settings.json into place")?;
    Ok(())
}
}