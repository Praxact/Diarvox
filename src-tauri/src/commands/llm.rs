use super::keys::ApiKeyStatus;
use crate::{llm, provider_keys};
use serde::{Deserialize, Serialize};
use std::time::Instant;
use tauri::{AppHandle, Emitter};

pub(crate) const TEST_SAMPLE: &str = "um so i think we should uh ship the new build tomorrow";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTestConfig {
    pub provider: String,
    pub model: String,
    pub base_url: String,
    pub prompt: String,
    pub max_tokens: u64,
    pub temperature: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTestResult {
    pub cleaned: String,
    pub latency_ms: u64,
    pub provider: String,
    pub model: String,
}

/// Returns the active text models Rig's catalog lists for a provider.
#[tauri::command]
pub(crate) fn list_llm_models(provider: String) -> Result<Vec<llm::LlmModelOption>, String> {
    llm::models_for(&provider)
}

/// Returns whether a key is stored for the LLM provider and its last-four hint.
/// Never returns the key.
#[tauri::command]
pub(crate) fn get_llm_key_status(provider: String) -> ApiKeyStatus {
    ApiKeyStatus::from_key(llm::get_llm_api_key(&provider))
}

/// Stores or deletes the shared provider key. Empty `key` deletes it for both
/// transcription and cleanup.
#[tauri::command]
pub(crate) fn set_llm_key(app: AppHandle, provider: String, key: String) -> Result<(), String> {
    let key = key.trim();
    let has_key = !key.is_empty();
    llm::set_llm_api_key(&provider, key)?;
    let _ = app.emit(
        "provider-key:changed",
        serde_json::json!({
            "provider": provider,
            "hasKey": has_key,
            "lastFour": provider_keys::last_four(key),
        }),
    );
    Ok(())
}

/// Runs cleanup on the fixed sample. The config is validated before keyring or
/// network access, and the result never contains the API key.
#[tauri::command]
pub(crate) async fn test_llm_cleanup(config: LlmTestConfig) -> Result<LlmTestResult, String> {
    let config = llm::config_from_parts(
        &config.provider,
        &config.model,
        &config.base_url,
        &config.prompt,
        config.max_tokens,
        config.temperature,
    )
    .map_err(|error| error.to_string())?;
    let provider = config.provider.as_str().to_string();
    let model = config.model.clone();
    let (cleaned, latency_ms) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(String, u64)> {
            let started = Instant::now();
            let cleaned = llm::clean_text(TEST_SAMPLE, &config)?;
            Ok((cleaned, started.elapsed().as_millis() as u64))
        })
        .await
        .map_err(|error| format!("cleanup test task failed: {error}"))?
        .map_err(|error| error.to_string())?;
    Ok(LlmTestResult {
        cleaned,
        latency_ms,
        provider,
        model,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_should_serialize_with_camel_case_fields() {
        let config = LlmTestConfig {
            provider: "local".into(),
            model: "qwen2.5:7b".into(),
            base_url: "http://localhost:11434/v1".into(),
            prompt: "Clean it.".into(),
            max_tokens: 512,
            temperature: 0.2,
        };

        let value = serde_json::to_value(config).unwrap();

        assert_eq!(value["baseUrl"], "http://localhost:11434/v1");
        assert_eq!(value["prompt"], "Clean it.");
        assert_eq!(value["maxTokens"], 512);
        assert_eq!(value["temperature"], 0.2);
        assert!(value.get("base_url").is_none());
    }

    #[test]
    fn test_result_should_serialize_with_camel_case_fields() {
        let result = LlmTestResult {
            cleaned: "Cleaned sample.".into(),
            latency_ms: 42,
            provider: "local".into(),
            model: "qwen2.5:7b".into(),
        };

        let value = serde_json::to_value(result).unwrap();

        assert_eq!(value["latencyMs"], 42);
        assert!(value.get("latency_ms").is_none());
    }

    #[test]
    fn fixed_sample_should_be_non_empty() {
        assert!(!TEST_SAMPLE.trim().is_empty());
    }

    #[test]
    fn list_llm_models_should_reject_an_unknown_provider() {
        let error = list_llm_models("bedrock".into()).unwrap_err();

        assert!(error.contains("Unknown LLM provider"), "got: {error}");
    }

    #[test]
    fn list_llm_models_should_return_catalog_rows_for_a_supported_provider() {
        let models = list_llm_models("openai".into()).expect("openai is supported");

        assert!(!models.is_empty());
    }

    #[test]
    fn get_llm_key_status_should_be_false_for_an_unknown_provider() {
        let status = get_llm_key_status("bedrock".into());

        assert!(!status.has_key);
        assert_eq!(status.last_four, None);
    }

    #[tokio::test]
    async fn test_llm_cleanup_should_reject_an_unknown_provider_before_keyring_access() {
        let error = test_llm_cleanup(LlmTestConfig {
            provider: "bedrock".into(),
            model: "model".into(),
            base_url: "http://localhost:11434/v1".into(),
            prompt: "Clean it.".into(),
            max_tokens: 512,
            temperature: 0.0,
        })
        .await
        .unwrap_err();

        assert!(error.contains("Unknown LLM provider"), "got: {error}");
    }

    #[tokio::test]
    async fn test_llm_cleanup_should_reject_an_azure_endpoint_before_keyring_access() {
        let error = test_llm_cleanup(LlmTestConfig {
            provider: "azure".into(),
            model: "deployment".into(),
            base_url: String::new(),
            prompt: "Clean it.".into(),
            max_tokens: 512,
            temperature: 0.0,
        })
        .await
        .unwrap_err();

        assert!(error.contains("Azure endpoint"), "got: {error}");
    }
}
