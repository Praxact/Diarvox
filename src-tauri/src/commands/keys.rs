use crate::AppState;
use crate::{provider_keys, whisper};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
/// Returns whether a key is stored for the provider (never returns the key itself).
#[tauri::command]
pub(crate) fn get_api_key_status(provider: String) -> bool {
    provider_keys::has_provider_key(&provider)
}

/// Stores or deletes the shared provider key. Empty `key` deletes it for both
/// transcription and cleanup.
#[tauri::command]
pub(crate) fn set_api_key(app: AppHandle, provider: String, key: String) -> Result<(), String> {
    let has_key = !key.trim().is_empty();
    provider_keys::set_provider_key(&provider, &key)?;
    let _ = app.emit(
        "provider-key:changed",
        serde_json::json!({ "provider": provider, "hasKey": has_key }),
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
            "openai" => "whisper-1",
            "openrouter" => "openai/whisper-large-v3",
            _ => return Err(format!("Unknown provider: {provider}")),
        }
        .to_string()
    };
    let provider_for_task = provider.clone();
    let result = tokio::task::spawn_blocking(move || {
        let p: Box<dyn whisper::WhisperProvider> = match provider_for_task.as_str() {
            "groq" => Box::new(whisper::GroqProvider {
                model: model.to_string(),
                api_key: key,
            }),
            "openai" => Box::new(whisper::OpenAIProvider {
                model: model.to_string(),
                api_key: key,
            }),
            "openrouter" => Box::new(whisper::OpenRouterProvider {
                model: model.to_string(),
                api_key: key,
            }),
            _ => return Err(anyhow::anyhow!("Unknown provider")),
        };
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
