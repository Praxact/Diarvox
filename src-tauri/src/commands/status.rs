use std::sync::Arc;
use serde::Serialize;
use tauri::State;
use crate::AppState;
use crate::LastError;
use crate::whisper;
use crate::whisper::find_whisper_cli_path;
/// Aggregated readiness snapshot for the dashboard (no secrets — key presence only).
#[derive(Debug, Clone, Serialize)]
pub struct HealthSnapshot {
    pub provider: String,
    pub model: String,
    pub model_downloaded: bool,
    pub mic: Option<String>,
    pub key_present: bool,
    pub cli_present: bool,
      pub hotkey: String,
      pub hotkey_mode: String,
      pub gpu_verified: Option<bool>,
      /// Device a transcription will actually use, given the current `compute`
      /// setting. `None` while the GPU self-test is still pending.
      pub active_compute: Option<String>,
  }

#[tauri::command]
pub(crate) fn get_health(state: State<'_, Arc<AppState>>) -> HealthSnapshot {
    let settings = state.settings.lock().clone();
    let local = settings.whisper_provider == "local";
    // Copy the probe verdict out before building the snapshot. A guard held in a
    // struct-literal field survives until the end of the statement, so taking it
    // inline and then calling a helper that locks again would deadlock — the
    // mutex is not reentrant.
    let gpu_verified = *state.gpu_verified.lock();
    let active_compute = active_compute_label(&settings, gpu_verified);
    HealthSnapshot {
        provider: settings.whisper_provider.clone(),
        model: settings.whisper_model.clone(),
        model_downloaded: if local {
            whisper::find_whisper_model_path_for_file(&settings.whisper_model).exists()
        } else {
            true
        },
        mic: settings.mic_device_id.clone(),
        key_present: if local {
            // Local needs no key; the dashboard shows n/a for it.
            false
        } else {
            whisper::get_api_key(&settings.whisper_provider).is_some()
        },
        cli_present: find_whisper_cli_path().exists(),
        hotkey: settings.hotkey.clone(),
        hotkey_mode: settings.hotkey_mode.clone(),
        gpu_verified,
        active_compute,
    }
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

/// Most recent daemon failure for the dashboard (`None` = all clear).
#[tauri::command]
pub(crate) fn get_last_error(state: State<'_, Arc<AppState>>) -> Option<LastError> {
    state.last_error.lock().clone()
}
