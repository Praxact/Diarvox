//! Persisted dictation settings — spec §7.
//!
//! Stored as JSON in `%APPDATA%\Diarvox\settings.json`. Mirrors the
//! frontend `DictationSettings` shape (`src/ui/src/components/settings/settings.tsx`).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Default system prompt for the post-transcription LLM cleanup stage.
/// Shared with the frontend at `shared/prompts/cleanup-llm-prompt.txt`.
pub(crate) const DEFAULT_LLM_PROMPT: &str =
    include_str!("../../shared/prompts/cleanup-llm-prompt.txt");

fn default_initial_prompt() -> String {
    // Empty = no prompt. A prompt that looks like instructions ("Transcribe clearly...")
    // gets echoed verbatim by whisper on short/noisy clips — that's the hallucination
    // you just hit. Leave empty by default; set a domain hint like "knife sharpening, kitchen"
    // in Settings only if you want to bias toward that vocabulary.
    String::new()
}

fn default_whisper_model() -> String {
    "ggml-base.bin".into()
}

fn default_provider() -> String {
    "local".into()
}

fn default_compute() -> String {
    "auto".into()
}

fn default_hotkey_mode() -> String {
    "hold".into()
}

fn default_speaker_labels() -> bool {
    false
}

fn default_meeting_echo_gate() -> bool {
    true
}

fn default_meeting_echo_threshold() -> f32 {
    0.02
}

fn default_dictation_echo_cancellation() -> bool {
    true
}

fn default_gradient_colors() -> [String; 4] {
    ["#00ccb1", "#7b61ff", "#ffc414", "#1ca0fb"].map(String::from)
}

fn default_gradient_mode() -> String {
    "solid".into()
}

fn default_gradient_solid_color() -> String {
    "#858585".into()
}

fn default_llm_provider() -> String {
    "local".into()
}

fn default_llm_model() -> String {
    String::new()
}

fn default_llm_base_url() -> String {
    "http://localhost:11434/v1".into()
}

fn default_llm_prompt() -> String {
    DEFAULT_LLM_PROMPT.into()
}

fn default_llm_max_tokens() -> u64 {
    4096
}

fn default_llm_temperature() -> f64 {
    0.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DictationSettings {
    /// Human-readable combo, e.g. "Ctrl+Win" or "Ctrl+Alt+Space".
    pub hotkey: String,
    /// Press behavior: "hold" (press-and-hold) or "toggle" (press again to stop).
    #[serde(default = "default_hotkey_mode")]
    pub hotkey_mode: String,
    /// cpal device name; None = system default.
    pub mic_device_id: Option<String>,
    /// "f32" | "f16" | "bf16" — applied on next model load.
    pub dtype: String,
    /// Register HKCU\...\Run for launch-at-login.
    pub launch_at_startup: bool,
    /// Restore prior clipboard after paste.
    pub restore_clipboard: bool,
    /// Legacy settings field retained for payload compatibility; LLM cleanup
    /// uses `llm_max_tokens` instead.
    pub max_tokens: usize,
    /// Enable the post-transcription LLM cleanup stage.
    #[serde(default)]
    pub llm_cleanup_enabled: bool,
    /// LLM provider: "local" or a supported cloud vendor.
    #[serde(default = "default_llm_provider")]
    pub llm_provider: String,
    /// Provider model identifier. Empty until the user chooses one.
    #[serde(default = "default_llm_model")]
    pub llm_model: String,
    /// Endpoint for the local provider or the Azure OpenAI resource.
    #[serde(default = "default_llm_base_url")]
    pub llm_base_url: String,
    /// System prompt for cleanup. Runtime validation fails closed when empty.
    #[serde(default = "default_llm_prompt")]
    pub llm_prompt: String,
    /// Maximum output tokens for the cleanup request (256-4096).
    #[serde(default = "default_llm_max_tokens")]
    pub llm_max_tokens: u64,
    /// Sampling temperature for cleanup (0.0-2.0).
    #[serde(default = "default_llm_temperature")]
    pub llm_temperature: f64,
    /// Overlay wave color (hex).
    pub visualizer_color: String,
    /// Overlay background color (hex).
    pub visualizer_background: String,
    /// Overlay gradient corner glows (hex): bottom-left, top-right, bottom-right, top-left.
    #[serde(default = "default_gradient_colors")]
    pub gradient_colors: [String; 4],
    /// Overlay frame style: "gradient" (4 corner glows) or "solid" (one flat color).
    #[serde(default = "default_gradient_mode")]
    pub gradient_mode: String,
    /// Overlay frame color (hex) used when `gradient_mode` is "solid".
    #[serde(default = "default_gradient_solid_color")]
    pub gradient_solid_color: String,
    /// Last user-selected top-left position of the overlay window.
    pub overlay_position: Option<OverlayPosition>,
    /// Initial prompt hint for whisper (domain bias). Empty = no prompt.
    #[serde(default = "default_initial_prompt")]
    pub initial_prompt: String,
    /// Whisper model filename under `models/` (e.g. `ggml-base.en.bin`).
    #[serde(default = "default_whisper_model")]
    pub whisper_model: String,
    /// Whisper provider: "local" | "groq" | "openai" | "openrouter"
    #[serde(default = "default_provider")]
    pub whisper_provider: String,
    /// Local compute device: "auto" (self-test decides) | "cpu" | "gpu" (forced).
    #[serde(default = "default_compute")]
    pub compute: String,
    /// Speaker labels for workspace imports: diarize + `Speaker N:` lines.
    #[serde(default = "default_speaker_labels")]
    pub speaker_labels: bool,
    /// How the remote meeting channel is labelled: diarized speakers, or a
    /// single `Participant` label with diarization skipped.
    pub meeting_speakers: MeetingSpeakerMode,
    /// User acknowledged the recording notice; gates `meeting_start`.
    #[serde(default)]
    pub meeting_consent_ack: bool,
    /// Drop mic segments that echo loud system audio.
    #[serde(default = "default_meeting_echo_gate")]
    pub meeting_echo_gate: bool,
    /// System RMS above which an overlapping mic segment is treated as echo.
    #[serde(default = "default_meeting_echo_threshold")]
    pub meeting_echo_threshold: f32,
    /// Reduce speaker playback picked up by the microphone during dictation.
    #[serde(default = "default_dictation_echo_cancellation")]
    pub dictation_echo_cancellation: bool,
    /// GPU self-test verdict (see `run_gpu_probe`). Absent on legacy installs
    /// → deserializes to fail-closed default via the struct-level `default`.
    pub gpu_probe: GpuProbeVerdict,
    /// One-off host speed measurement used to size transcription timeouts.
    #[serde(default)]
    pub host_calibration: HostCalibration,
}

/// How meeting transcripts label the remote channel.
///
/// Replaces the old `meeting_labels` boolean so "render labels" and "run
/// diarization" can never contradict each other. Older settings files that
/// still carry `meetingLabels` deserialize to the default, because serde
/// ignores unknown keys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MeetingSpeakerMode {
    /// Diarize the system channel: `You` / `Speaker 1..N`.
    #[default]
    Diarized,
    /// Skip diarization: `You` / `Participant`.
    Participant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPosition {
    pub x: i32,
    pub y: i32,
}

/// Persisted GPU self-test verdict. Fail-closed: a fresh or legacy install
/// deserializes to `verified_ok: false`, so local inference uses CPU until
/// `run_gpu_probe` proves the GPU path on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuProbeVerdict {
    pub verified_ok: bool,
    pub whisper_version: String,
    /// Self-test logic revision (see `GPU_PROBE_REV` in whisper/mod.rs). A cached
    /// verdict from an older probe revision is discarded and re-probed, so a
    /// buggy probe can never permanently whitelist a broken GPU.
    pub probe_rev: u32,
    /// Which GPU compute path the probe cleared. Some Vulkan drivers advertise
    /// fp16 but produce numerically wrong results with it (observed on an AMD
    /// Vega 8 with a 2021 driver: every transcription was silently corrupted).
    /// Forcing f32 via `GGML_VK_DISABLE_F16` costs 22-48% throughput but yields
    /// bit-identical output to CPU, so the probe tries fp16 first and records
    /// which path passed rather than assuming one is correct everywhere.
    #[serde(default)]
    pub mode: GpuProbeMode,
}

/// Host speed calibration: how long this machine takes per unit of cost.
///
/// The relative cost of each model is a property of the model, but converting
/// those units to wall-clock seconds is a property of the hardware. Measured
/// once by timing `tiny`, then persisted — a machine an order of magnitude faster
/// than the one the fallback constant was fitted on would otherwise be served
/// timeouts sized for the slow host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HostCalibration {
    /// Wall-clock seconds per second-of-audio per cost unit, from the `tiny`
    /// measurement. Zero means "never measured" — `f64` has no in-band null that
    /// survives a JSON round-trip, so absence is carried by this sentinel.
    pub cost_rate: f64,
    /// whisper version the timing was taken against.
    pub whisper_version: String,
    /// Calibration logic revision; bump to force a re-measure.
    pub calibration_rev: u32,
    /// Clip length that was transcribed, so the figure is interpretable.
    pub probe_audio_secs: f32,
}

impl Default for HostCalibration {
    fn default() -> Self {
        Self {
            cost_rate: 0.0,
            whisper_version: String::new(),
            calibration_rev: 0,
            probe_audio_secs: 0.0,
        }
    }
}

impl HostCalibration {
    /// True when a usable measurement is stored for this whisper version and the
    /// current calibration logic.
    pub fn is_usable(&self, whisper_version: &str, rev: u32) -> bool {
        self.cost_rate > 0.0
            && self.calibration_rev == rev
            && !whisper_version.is_empty()
            && whisper_version != "unknown"
            && self.whisper_version == whisper_version
    }
}

/// GPU compute path that passed the self-test. `Cpu` means no GPU path worked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuProbeMode {
    #[default]
    Cpu,
    GpuF16,
    GpuF32,
}

impl Default for GpuProbeVerdict {
    fn default() -> Self {
        Self {
            verified_ok: false,
            whisper_version: String::new(),
            probe_rev: 0,
            mode: GpuProbeMode::Cpu,
        }
    }
}

impl Default for DictationSettings {
    fn default() -> Self {
        Self {
            hotkey: "Ctrl+Alt".into(), // was Ctrl+Win — Win is swallowed by Start menu, causing stuck overlay
            hotkey_mode: default_hotkey_mode(),
            mic_device_id: None,
            dtype: "f32".into(),
            launch_at_startup: false,
            restore_clipboard: true,
            max_tokens: 256,
            llm_cleanup_enabled: false,
            llm_provider: default_llm_provider(),
            llm_model: default_llm_model(),
            llm_base_url: default_llm_base_url(),
            llm_prompt: default_llm_prompt(),
            llm_max_tokens: default_llm_max_tokens(),
            llm_temperature: default_llm_temperature(),
            visualizer_color: "#F1F1F1".into(),
            visualizer_background: "#141414".into(),
            gradient_mode: default_gradient_mode(),
            gradient_solid_color: default_gradient_solid_color(),
            gradient_colors: default_gradient_colors(),
            overlay_position: None,
            initial_prompt: default_initial_prompt(),
            whisper_model: default_whisper_model(),
            whisper_provider: default_provider(),
            compute: default_compute(),
            speaker_labels: default_speaker_labels(),
            meeting_speakers: MeetingSpeakerMode::default(),
            meeting_consent_ack: false,
            meeting_echo_gate: default_meeting_echo_gate(),
            meeting_echo_threshold: default_meeting_echo_threshold(),
            dictation_echo_cancellation: default_dictation_echo_cancellation(),
            gpu_probe: GpuProbeVerdict::default(),
            host_calibration: HostCalibration::default(),
        }
    }
}

impl DictationSettings {
    fn path() -> Result<PathBuf> {
        let dir = crate::platform::data_dir()?;
        std::fs::create_dir_all(&dir).context("failed to create Diarvox dir")?;
        Ok(dir.join("settings.json"))
    }

    /// Loads settings from disk, falling back to defaults on any error.
    /// Hotkey combos are never rewritten — any user binding (including Win) loads as-is.
    pub fn load() -> Self {
        let Ok(path) = Self::path() else {
            return Self::default();
        };
        let mut settings = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        let mut needs_save = false;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_llm_fields_should_use_the_documented_defaults() {
        let settings: DictationSettings = serde_json::from_str("{}").unwrap();

        assert!(!settings.llm_cleanup_enabled);
        assert_eq!(settings.llm_provider, "local");
        assert_eq!(settings.llm_model, "");
        assert_eq!(settings.llm_base_url, "http://localhost:11434/v1");
        assert_eq!(settings.llm_prompt, DEFAULT_LLM_PROMPT);
        assert_eq!(settings.llm_max_tokens, 4096);
        assert_eq!(settings.llm_temperature, 0.0);
    }

    #[test]
    fn missing_meeting_fields_should_use_the_documented_defaults() {
        let settings: DictationSettings = serde_json::from_str("{}").unwrap();

        assert_eq!(settings.meeting_speakers, MeetingSpeakerMode::Diarized);
        assert!(!settings.meeting_consent_ack);
        assert!(settings.meeting_echo_gate);
        assert_eq!(settings.meeting_echo_threshold, 0.02);
    }

    #[test]
    fn missing_dictation_echo_cancellation_should_default_to_true() {
        let settings: DictationSettings = serde_json::from_str("{}").unwrap();

        assert!(settings.dictation_echo_cancellation);

        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains(r#""dictationEchoCancellation":true"#));
    }

    #[test]
    fn legacy_meeting_labels_key_should_be_ignored() {
        let settings: DictationSettings =
            serde_json::from_str(r#"{"meetingLabels": false}"#).unwrap();

        assert_eq!(settings.meeting_speakers, MeetingSpeakerMode::Diarized);
    }

    #[test]
    fn meeting_speaker_mode_should_round_trip_through_json() {
        let settings = DictationSettings {
            meeting_speakers: MeetingSpeakerMode::Participant,
            ..DictationSettings::default()
        };

        let json = serde_json::to_string(&settings).unwrap();
        let restored: DictationSettings = serde_json::from_str(&json).unwrap();

        assert_eq!(restored.meeting_speakers, MeetingSpeakerMode::Participant);
        assert!(json.contains(r#""meetingSpeakers":"participant""#));
    }

    #[test]
    fn default_llm_prompt_should_not_expose_transcript_tags() {
        assert!(!DEFAULT_LLM_PROMPT.contains("<transcript>"));
        assert!(!DEFAULT_LLM_PROMPT.contains("</transcript>"));
    }

    #[test]
    fn llm_fields_should_round_trip_through_json() {
        let settings = DictationSettings {
            llm_cleanup_enabled: true,
            llm_provider: "openrouter".into(),
            llm_model: "openai/gpt-4o-mini".into(),
            llm_base_url: "https://gateway.example/v1".into(),
            llm_prompt: "Custom prompt.".into(),
            llm_max_tokens: 512,
            llm_temperature: 0.3,
            ..DictationSettings::default()
        };

        let json = serde_json::to_string(&settings).unwrap();
        let restored: DictationSettings = serde_json::from_str(&json).unwrap();

        assert!(restored.llm_cleanup_enabled);
        assert_eq!(restored.llm_provider, "openrouter");
        assert_eq!(restored.llm_model, "openai/gpt-4o-mini");
        assert_eq!(restored.llm_base_url, "https://gateway.example/v1");
        assert_eq!(restored.llm_prompt, "Custom prompt.");
        assert_eq!(restored.llm_max_tokens, 512);
        assert_eq!(restored.llm_temperature, 0.3);
    }
}
