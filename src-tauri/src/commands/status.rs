use crate::llm;
use crate::whisper;
use crate::whisper::find_whisper_cli_path;
use crate::AppState;
use crate::LastError;
use serde::Serialize;
use std::sync::Arc;
use tauri::State;
/// Aggregated readiness snapshot for the dashboard (no secrets — key presence only).
#[derive(Debug, Clone, Serialize)]
pub struct HealthSnapshot {
    pub provider: String,
    pub model: String,
    pub model_downloaded: bool,
    /// Catalog row for the selected local model, including capability. `None`
    /// for cloud providers or an id outside the local catalog.
    pub model_info: Option<whisper::WhisperModelInfo>,
    pub mic: Option<String>,
    pub key_present: bool,
    /// Optional cleanup stage. Its settings are reported even when disabled so
    /// the dashboard can show what is configured.
    pub llm_cleanup_enabled: bool,
    pub llm_provider: String,
    pub llm_model: String,
    /// A key is stored for the cleanup provider. False for self-hosted cleanup
    /// and while cleanup is disabled.
    pub llm_key_present: bool,
    /// True when cleanup is disabled, or when it is enabled and both its
    /// settings and (for cloud providers) its API key are usable.
    pub llm_ready: bool,
    pub cli_present: bool,
    pub hotkey: String,
    pub hotkey_mode: String,
    /// Listener failure blocking the hotkey, or `None` when it is working.
    pub hotkey_error: Option<String>,
    pub gpu_verified: Option<bool>,
    /// Device a transcription will actually use, given the current `compute`
    /// setting. `None` while the GPU self-test is still pending.
    pub active_compute: Option<String>,
    /// Host speed measurement currently in use for timeout budgets. `None`
    /// until calibration has run, at which point the app falls back to a
    /// constant fitted on the development machine.
    pub calibration: Option<CalibrationInfo>,
}

/// Host calibration state, for display in Settings.
#[derive(Debug, Clone, Serialize)]
pub struct CalibrationInfo {
    /// Wall-clock seconds per second-of-audio per cost unit.
    pub cost_rate: f64,
    /// Clip length the measurement was taken from, so the figure is readable.
    pub probe_audio_secs: f32,
    /// whisper version the measurement was taken against.
    pub whisper_version: String,
    /// `true` when this measurement no longer matches the installed whisper
    /// or the current calibration logic, and will be re-taken at next start.
    pub stale: bool,
}

#[tauri::command]
pub(crate) async fn get_health(state: State<'_, Arc<AppState>>) -> Result<HealthSnapshot, String> {
    let settings = state.settings.lock().clone();
    let gpu_verified = *state.gpu_verified.lock();
    let hotkey_error = state.hotkey_error.lock().clone();
    let local = settings.whisper_provider == "local";
    let whisper_provider = settings.whisper_provider.clone();
    let llm_provider = settings.llm_provider.clone();
    let cleanup_enabled = settings.llm_cleanup_enabled;
    // One bounded keyring task for both checks so a hung Secret Service cannot
    // stack two 10s timeouts before the dashboard gets a snapshot.
    let (key_present, llm_key_present) = super::keys::run_keyring(move || {
        let key_present = if local {
            false
        } else {
            crate::provider_keys::has_provider_key(&whisper_provider)?
        };
        let llm_key_present = if cleanup_enabled && llm_provider != "local" {
            crate::provider_keys::has_provider_key(&llm_provider)?
        } else {
            false
        };
        Ok((key_present, llm_key_present))
    })
    .await
    .unwrap_or_else(|error| {
        eprintln!("warning: failed to check saved API keys: {error}");
        (false, false)
    });
    Ok(health_snapshot(
        settings,
        gpu_verified,
        hotkey_error,
        key_present,
        llm_key_present,
    ))
}

fn health_snapshot(
    settings: crate::settings::DictationSettings,
    gpu_verified: Option<bool>,
    hotkey_error: Option<String>,
    key_present: bool,
    llm_key_present: bool,
) -> HealthSnapshot {
    let local = settings.whisper_provider == "local";
    let active_compute = active_compute_label(&settings, gpu_verified);
    let calibration = calibration_info(&settings);
    let model_info = if local {
        whisper::model_info_for(&settings.whisper_model)
    } else {
        None
    };
    let model_downloaded = if local {
        model_info.as_ref().map_or_else(
            || whisper::find_whisper_model_path_for_file(&settings.whisper_model).exists(),
            |info| info.is_downloaded,
        )
    } else {
        true
    };
    let llm_ready = llm_cleanup_ready(&settings, llm_key_present);
    HealthSnapshot {
        provider: settings.whisper_provider.clone(),
        model: settings.whisper_model.clone(),
        model_downloaded,
        model_info,
        mic: settings.mic_device_id.clone(),
        key_present,
        llm_cleanup_enabled: settings.llm_cleanup_enabled,
        llm_provider: settings.llm_provider.clone(),
        llm_model: settings.llm_model.clone(),
        llm_key_present,
        llm_ready,
        cli_present: find_whisper_cli_path().exists(),
        hotkey: settings.hotkey.clone(),
        hotkey_mode: settings.hotkey_mode.clone(),
        hotkey_error,
        gpu_verified,
        active_compute,
        calibration,
    }
}

/// Mirrors the validation `clean_or_raw` does before attempting cleanup. A
/// disabled stage is ready by definition; an enabled one must have valid
/// settings and, for cloud providers, a stored key.
fn llm_cleanup_ready(settings: &crate::settings::DictationSettings, key_present: bool) -> bool {
    !settings.llm_cleanup_enabled
        || (llm::config_from_settings(settings).is_ok()
            && (settings.llm_provider == "local" || key_present))
}

/// Calibration state for display. A stored measurement is reported even when
/// it no longer applies, flagged `stale`, so Settings can say why it will be
/// re-taken rather than silently showing nothing.
fn calibration_info(settings: &crate::settings::DictationSettings) -> Option<CalibrationInfo> {
    let stored = &settings.host_calibration;
    if stored.cost_rate <= 0.0 {
        return None;
    }
    let version = whisper::whisper_cli_version();
    Some(CalibrationInfo {
        cost_rate: stored.cost_rate,
        probe_audio_secs: stored.probe_audio_secs,
        whisper_version: stored.whisper_version.clone(),
        stale: !stored.is_usable(&version, whisper::CALIBRATION_REV),
    })
}

/// Human-readable device label for the settings page. A forced setting wins
/// over the probe verdict; `auto` reports what the probe cleared, or nothing
/// while it is still running. Takes the verdict as a value, not the mutex.
fn active_compute_label(
    settings: &crate::settings::DictationSettings,
    gpu_verified: Option<bool>,
) -> Option<String> {
    match settings.compute.as_str() {
        "cpu" => Some("CPU (forced)".into()),
        "gpu" => Some("GPU (forced, unverified)".into()),
        _ => match gpu_verified {
            Some(true) => Some(
                match settings.gpu_probe.mode {
                    crate::settings::GpuProbeMode::GpuF32 => "GPU (fp32)",
                    _ => "GPU (fp16)",
                }
                .into(),
            ),
            Some(false) => Some("CPU (self-test found no working GPU path)".into()),
            None => None,
        },
    }
}

/// Discards the stored host measurement so the next launch re-times the host.
///
/// Useful when the machine's performance has changed — a different battery
/// state, a driver update, or a calibration taken while the machine was
/// unusually busy. The in-process value is pinned until restart by design, so
/// this only takes effect on the next launch.
#[tauri::command]
pub(crate) fn recalibrate_host(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let mut settings = state.settings.lock();
    settings.host_calibration = crate::settings::HostCalibration::default();
    settings.save().map_err(|e| format!("{e:#}"))
}

/// Most recent daemon failure for the dashboard (`None` = all clear).
#[tauri::command]
pub(crate) fn get_last_error(state: State<'_, Arc<AppState>>) -> Option<LastError> {
    state.last_error.lock().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{DictationSettings, HostCalibration};

    /// Settings carrying a host measurement, for the tests below.
    fn settings_with_calibration(version: &str) -> DictationSettings {
        DictationSettings {
            host_calibration: HostCalibration {
                cost_rate: 0.53,
                probe_audio_secs: 6.5,
                whisper_version: version.into(),
                calibration_rev: whisper::CALIBRATION_REV,
            },
            ..Default::default()
        }
    }

    fn cleanup_settings(provider: &str, model: &str) -> DictationSettings {
        DictationSettings {
            llm_cleanup_enabled: true,
            llm_provider: provider.into(),
            llm_model: model.into(),
            ..Default::default()
        }
    }

    #[test]
    fn llm_cleanup_should_be_ready_when_disabled() {
        assert!(llm_cleanup_ready(&DictationSettings::default(), false));
    }

    #[test]
    fn llm_cleanup_should_require_a_model_for_local_cleanup() {
        let mut settings = cleanup_settings("local", "");
        assert!(!llm_cleanup_ready(&settings, false));

        settings.llm_model = "qwen2.5:7b".into();
        assert!(llm_cleanup_ready(&settings, false));
    }

    #[test]
    fn llm_cleanup_should_require_a_key_for_cloud_cleanup() {
        let settings = cleanup_settings("groq", "llama-3.1-8b-instant");
        assert!(!llm_cleanup_ready(&settings, false));
        assert!(llm_cleanup_ready(&settings, true));
    }

    /// The cleanup fields are part of the unchecked `get_health` IPC contract;
    /// keep them snake_case to match the TypeScript interface.
    #[test]
    fn health_snapshot_should_serialize_cleanup_fields_snake_case() {
        let snapshot = HealthSnapshot {
            provider: "local".into(),
            model: "ggml-base.en.bin".into(),
            model_downloaded: true,
            model_info: None,
            mic: None,
            key_present: false,
            llm_cleanup_enabled: true,
            llm_provider: "groq".into(),
            llm_model: "llama-3.1-8b-instant".into(),
            llm_key_present: true,
            llm_ready: true,
            cli_present: true,
            hotkey: "Ctrl+Alt".into(),
            hotkey_mode: "hold".into(),
            hotkey_error: None,
            gpu_verified: None,
            active_compute: None,
            calibration: None,
        };
        let json = serde_json::to_string(&snapshot).expect("serializes");
        for field in [
            "llm_cleanup_enabled",
            "llm_provider",
            "llm_model",
            "llm_key_present",
            "llm_ready",
        ] {
            assert!(
                json.contains(&format!("\"{field}\":")),
                "expected {field} in {json}"
            );
        }
        for camel in [
            "llmCleanupEnabled",
            "llmProvider",
            "llmModel",
            "llmKeyPresent",
            "llmReady",
        ] {
            assert!(
                !json.contains(camel),
                "unexpected camelCase field {camel} in {json}"
            );
        }
    }

    /// A stored measurement must be reported so Settings can show what was
    /// measured, not just that one exists.
    #[test]
    fn calibration_info_should_report_a_stored_measurement() {
        let version = whisper::whisper_cli_version();
        let info = calibration_info(&settings_with_calibration(&version))
            .expect("a stored measurement must be reported");
        assert_eq!(info.probe_audio_secs, 6.5);
        assert!((info.cost_rate - 0.53).abs() < f64::EPSILON);
    }

    /// Before the first calibration there is nothing to report, and the UI must
    /// fall back to the default estimate rather than showing a zero rate.
    #[test]
    fn calibration_info_should_be_none_before_measuring() {
        let settings = DictationSettings::default();
        assert!(calibration_info(&settings).is_none());
    }

    /// A measurement taken against a different whisper build, or by older
    /// calibration logic, is still shown — flagged stale so the reason is visible
    /// rather than the row silently disappearing.
    #[test]
    fn calibration_info_should_flag_a_stale_measurement() {
        let info = calibration_info(&settings_with_calibration("0.0.0-impossible"))
            .expect("a stale measurement is still reported");
        assert!(info.stale, "a mismatched whisper version must be flagged");
    }

    #[test]
    fn calibration_info_should_not_flag_a_current_measurement_stale() {
        let version = whisper::whisper_cli_version();
        // Only meaningful when whisper-cli is present; skip rather than assert on
        // a machine where the version cannot be read.
        if version == "unknown" {
            return;
        }
        let info = calibration_info(&settings_with_calibration(&version)).expect("reported");
        assert!(!info.stale);
    }

    /// The serialized field names must match what the frontend declares.
    ///
    ///  carries no `rename_all`, so it serializes snake_case and the
    /// TypeScript interface mirrors that. This nested struct previously carried
    /// `rename_all = \camelCase\`, which made it emit `costRate` against a
    /// `cost_rate` declaration and crashed the settings page on `.toFixed`.
    /// `invoke<T>` is an unchecked cast, so only a test catches this.
    #[test]
    fn calibration_info_should_serialize_snake_case_to_match_the_snapshot() {
        let json = serde_json::to_string(&CalibrationInfo {
            cost_rate: 0.53,
            probe_audio_secs: 6.5,
            whisper_version: "1.9.3-dev".into(),
            stale: false,
        })
        .expect("serializes");
        for field in ["cost_rate", "probe_audio_secs", "whisper_version", "stale"] {
            assert!(
                json.contains(field),
                "expected snake_case field {field} in {json}"
            );
        }
        for camel in ["costRate", "probeAudioSecs", "whisperVersion"] {
            assert!(
                !json.contains(camel),
                "unexpected camelCase field {camel} in {json}"
            );
        }
    }

    /// The selected model row is embedded in the health snapshot; its fields
    /// must stay snake_case for the TypeScript interface.
    #[test]
    fn model_info_should_serialize_snake_case_to_match_the_snapshot() {
        let info = whisper::model_info_for("ggml-base.en.bin").expect("base.en in catalog");
        let json = serde_json::to_string(&info).expect("serializes");
        for field in ["size_mb", "is_downloaded", "capability", "capability_hint"] {
            assert!(
                json.contains(&format!("\"{field}\":")),
                "expected {field} in {json}"
            );
        }
        for camel in ["sizeMb", "isDownloaded", "capabilityHint"] {
            assert!(
                !json.contains(camel),
                "unexpected camelCase field {camel} in {json}"
            );
        }
    }

    /// The active-device label must reflect a forced choice over the probe
    /// verdict, and must not deadlock by re-locking inside the snapshot.
    #[test]
    fn active_compute_label_should_reflect_forced_settings() {
        let with_compute = |compute: &str| DictationSettings {
            compute: compute.into(),
            ..Default::default()
        };
        for forced in ["cpu", "gpu"] {
            assert!(
                active_compute_label(&with_compute(forced), Some(true))
                    .is_some_and(|label| label.contains("forced")),
                "{forced} must be reported as forced even when the probe passed"
            );
        }
        // Pending probe -> nothing to claim yet.
        assert!(active_compute_label(&with_compute("auto"), None).is_none());
    }
}
