use crate::AppState;
use crate::{provider_keys, whisper};
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

/// UI-safe key status: presence plus a non-secret last-four hint.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApiKeyStatus {
    pub(crate) has_key: bool,
    pub(crate) last_four: Option<String>,
}

impl ApiKeyStatus {
    /// Builds the IPC status shape without exposing the key.
    pub(crate) fn from_key(key: Option<String>) -> Self {
        Self {
            has_key: key.is_some(),
            last_four: key.as_deref().and_then(provider_keys::last_four),
        }
    }
}

/// Returns whether a key is stored and its last-four hint. Never returns the key.
#[tauri::command]
pub(crate) fn get_api_key_status(provider: String) -> ApiKeyStatus {
    key_status(&provider, provider_keys::get_provider_key)
}

/// Stores or deletes the shared provider key. Empty `key` deletes it for both
/// transcription and cleanup.
#[tauri::command]
pub(crate) fn set_api_key(app: AppHandle, provider: String, key: String) -> Result<(), String> {
    let key = key.trim();
    store_key_and_notify(&app, &provider, key, provider_keys::set_provider_key)
}

/// Builds the IPC status for a provider's stored key via `fetch`.
pub(crate) fn key_status(
    provider: &str,
    fetch: impl FnOnce(&str) -> Option<String>,
) -> ApiKeyStatus {
    ApiKeyStatus::from_key(fetch(provider))
}

/// Stores a provider key via `store` and broadcasts the change to the UI.
pub(crate) fn store_key_and_notify(
    app: &AppHandle,
    provider: &str,
    key: &str,
    store: impl FnOnce(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    store(provider, key)?;
    let _ = app.emit(
        "provider-key:changed",
        serde_json::json!({
            "provider": provider,
            "hasKey": !key.is_empty(),
            "lastFour": provider_keys::last_four(key),
        }),
    );
    Ok(())
}

/// Probes the provider with a tiny silent WAV to validate the key. Emits `whisper:key-test-result`.
#[tauri::command]
pub(crate) async fn test_whisper_key(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
    provider: String,
) -> Result<(), String> {
    let key = provider_keys::get_provider_key(&provider)
        .ok_or_else(|| format!("No API key for {provider} — set it first"))?;
    let samples = vec![0.0f32; 8000];
    // Use the model the user actually selected in Settings (falls back to provider default if empty/invalid)
    let model_from_settings = state.settings.lock().whisper_model.clone();
    let model = if whisper::cloud_model_allowed(&model_from_settings) {
        model_from_settings
    } else {
        match provider.as_str() {
            "groq" => "whisper-large-v3",
            "openai" => "gpt-transcribe",
            "openrouter" => "openai/whisper-large-v3",
            _ => return Err(format!("Unknown provider: {provider}")),
        }
        .to_string()
    };
    let provider_for_task = provider.clone();
    let result = tokio::task::spawn_blocking(move || {
        let p = whisper::cloud_provider_for(&provider_for_task, model, key)?;
        p.transcribe(&samples, None, None)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string());

    match result {
        Ok(_) => {
            let _ = window.emit(
                "whisper:key-test-result",
                serde_json::json!({ "provider": provider, "ok": true }),
            );
            Ok(())
        }
        Err(e) => {
            let msg = e.to_string();
            let _ = window.emit(
                "whisper:key-test-result",
                serde_json::json!({ "provider": provider, "ok": false, "error": msg }),
            );
            Err(msg)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_status_should_expose_the_last_four_for_long_keys() {
        let status = ApiKeyStatus::from_key(Some("gsk_1234567890".into()));

        assert_eq!(status.last_four.as_deref(), Some("7890"));
    }

    #[test]
    fn api_key_status_should_hide_the_last_four_for_short_keys() {
        let status = ApiKeyStatus::from_key(Some("short".into()));

        assert_eq!(status.last_four, None);
    }

    #[test]
    fn api_key_status_should_serialize_with_camel_case_and_no_key() {
        let status = ApiKeyStatus::from_key(Some("gsk_1234567890".into()));
        let value = serde_json::to_value(status).unwrap();

        assert_eq!(value["hasKey"], true);
        assert_eq!(value["lastFour"], "7890");
        assert!(value.get("key").is_none());
    }
}
