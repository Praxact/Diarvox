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
}

#[tauri::command]
pub(crate) fn get_health(state: State<'_, Arc<AppState>>) -> HealthSnapshot {
    let settings = state.settings.lock().clone();
    let local = settings.whisper_provider == "local";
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
        gpu_verified: *state.gpu_verified.lock(),
    }
}

/// Most recent daemon failure for the dashboard (`None` = all clear).
#[tauri::command]
pub(crate) fn get_last_error(state: State<'_, Arc<AppState>>) -> Option<LastError> {
    state.last_error.lock().clone()
}
