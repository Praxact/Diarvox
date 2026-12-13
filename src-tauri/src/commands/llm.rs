use super::keys::{key_status, store_key_and_notify, ApiKeyStatus};
use crate::llm::{self, catalog};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub(crate) const TEST_SAMPLE: &str = "um so i think we should uh ship the new build tomorrow";

const REFRESH_URL: &str = "https://models.dev/api.json";
const MAX_RESPONSE_BYTES: usize = 20 * 1024 * 1024;
const REFRESH_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_REDIRECTS: usize = 3;

/// Providers whose API key is shared between cloud STT and cleanup.
const SHARED_KEY_PROVIDERS: &[&str] = &["groq", "openai", "openrouter"];

/// The wire a provider speaks, so the picker can explain what it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum LlmProviderFormat {
    Local,
    OpenAiCompatible,
    AnthropicCompatible,
    GeminiNative,
    Azure,
}

/// Where the provider appears in the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum LlmProviderCategory {
    Local,
    Popular,
    Cloud,
}

/// One row of the cleanup provider picker.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LlmProviderOption {
    pub id: String,
    pub name: String,
    pub format: LlmProviderFormat,
    pub requires_key: bool,
    pub env_hint: Option<String>,
    pub doc_url: Option<String>,
    pub base_url: String,
    pub model_count: usize,
    pub category: LlmProviderCategory,
    pub shares_key_with_stt: bool,
}

/// Metadata for a successful catalog refresh.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogRefresh {
    pub provider_count: usize,
    pub generated_at: String,
    pub source: String,
}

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

/// Returns every cleanup provider that Diarvox can authenticate to, local
/// first, then popular, then the rest.
#[tauri::command]
pub(crate) fn list_llm_providers() -> Vec<LlmProviderOption> {
    let mut options = vec![local_option()];
    options.extend(
        catalog::providers()
            .iter()
            .filter(|entry| entry.id != catalog::LEGACY_GEMINI_PROVIDER)
            .map(catalog_option),
    );
    options.sort_by_key(provider_sort_key);
    options
}

fn local_option() -> LlmProviderOption {
    LlmProviderOption {
        id: catalog::LOCAL_PROVIDER.to_string(),
        name: "Self-hosted".to_string(),
        format: LlmProviderFormat::Local,
        requires_key: false,
        env_hint: None,
        doc_url: None,
        base_url: String::new(),
        model_count: llm::models_for(catalog::LOCAL_PROVIDER).map_or(0, |models| models.len()),
        category: LlmProviderCategory::Local,
        shares_key_with_stt: false,
    }
}

fn catalog_option(entry: &catalog::ProviderEntry) -> LlmProviderOption {
    LlmProviderOption {
        id: entry.id.clone(),
        name: entry.name.clone(),
        format: format_for(entry),
        requires_key: true,
        env_hint: entry.env.first().cloned(),
        doc_url: (!entry.doc.is_empty()).then(|| entry.doc.clone()),
        base_url: entry.api.clone(),
        model_count: entry.models.len(),
        category: category_for(&entry.id),
        shares_key_with_stt: SHARED_KEY_PROVIDERS.contains(&entry.id.as_str()),
    }
}

fn format_for(entry: &catalog::ProviderEntry) -> LlmProviderFormat {
    if entry.id == catalog::AZURE_PROVIDER {
        return LlmProviderFormat::Azure;
    }
    match catalog::wire_format(entry) {
        catalog::WireFormat::OpenAiCompatible => LlmProviderFormat::OpenAiCompatible,
        catalog::WireFormat::AnthropicCompatible => LlmProviderFormat::AnthropicCompatible,
        catalog::WireFormat::GeminiNative => LlmProviderFormat::GeminiNative,
    }
}

fn category_for(id: &str) -> LlmProviderCategory {
    if catalog::POPULAR_PROVIDERS.contains(&id) {
        LlmProviderCategory::Popular
    } else {
        LlmProviderCategory::Cloud
    }
}

fn provider_sort_key(option: &LlmProviderOption) -> (u8, usize, String) {
    let group = match option.category {
        LlmProviderCategory::Local => 0,
        LlmProviderCategory::Popular => 1,
        LlmProviderCategory::Cloud => 2,
    };
    let rank = catalog::POPULAR_PROVIDERS
        .iter()
        .position(|id| *id == option.id)
        .unwrap_or(usize::MAX);
    (group, rank, option.name.to_lowercase())
}

/// Returns the active text models the bundled catalog lists for a provider.
#[tauri::command]
pub(crate) fn list_llm_models(provider: String) -> Result<Vec<llm::LlmModelOption>, String> {
    llm::models_for(&provider)
}

/// Downloads the Models.dev snapshot, validates it, and writes it to the
/// per-user cache. The bundled catalog stays active until the next restart.
#[tauri::command]
pub(crate) async fn refresh_llm_provider_catalog(app: AppHandle) -> Result<CatalogRefresh, String> {
    let snapshot = fetch_snapshot().await?;
    let refreshed = catalog::refresh_from_snapshot(&snapshot)?;
    let path = catalog::cache_path().ok_or_else(|| {
        "The app data directory is unavailable; cannot store the refreshed catalog.".to_string()
    })?;
    catalog::write_cache(&path, &refreshed)?;
    let _ = app.emit("llm:providers-refreshed", ());
    Ok(CatalogRefresh {
        provider_count: refreshed.providers.len(),
        generated_at: refreshed.generated_at,
        source: refreshed.source,
    })
}

async fn fetch_snapshot() -> Result<String, String> {
    fetch_snapshot_from(REFRESH_URL).await
}

async fn fetch_snapshot_from(url: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(REFRESH_TIMEOUT)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error(std::io::Error::other("too many redirects"))
            } else if attempt.url().scheme() != "https" {
                attempt.error(std::io::Error::other("redirect must use https"))
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|error| format!("Could not create the catalog client: {error}"))?;

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Could not reach models.dev: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "models.dev returned HTTP {}.",
            response.status().as_u16()
        ));
    }
    if let Some(length) = response.content_length() {
        if length > MAX_RESPONSE_BYTES as u64 {
            return Err(format!(
                "The models.dev response is {length} bytes; the limit is 20 MiB."
            ));
        }
    }

    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|error| format!("Could not read the models.dev response: {error}"))?;
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err("The models.dev response exceeds 20 MiB.".to_string());
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| "The models.dev response is not valid UTF-8.".to_string())
}

/// Returns whether a key is stored for the LLM provider and its last-four hint.
/// Never returns the key.
#[tauri::command]
pub(crate) async fn get_llm_key_status(provider: String) -> Result<ApiKeyStatus, String> {
    key_status(provider, llm::get_llm_api_key).await
}

/// Stores or deletes the shared provider key. Empty `key` deletes it for both
/// transcription and cleanup.
#[tauri::command]
pub(crate) async fn set_llm_key(
    app: AppHandle,
    provider: String,
    key: String,
) -> Result<(), String> {
    store_key_and_notify(app, provider, key, llm::set_llm_api_key).await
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
    fn llm_provider_option_should_serialize_with_camel_case_fields() {
        let option = LlmProviderOption {
            id: "aki-io".into(),
            name: "Aki".into(),
            format: LlmProviderFormat::OpenAiCompatible,
            requires_key: true,
            env_hint: Some("AKI_API_KEY".into()),
            doc_url: Some("https://aki.io/docs".into()),
            base_url: "https://api.aki.io/v1".into(),
            model_count: 3,
            category: LlmProviderCategory::Cloud,
            shares_key_with_stt: false,
        };

        let value = serde_json::to_value(option).unwrap();

        assert_eq!(value["format"], "openAiCompatible");
        assert_eq!(value["category"], "cloud");
        assert_eq!(value["requiresKey"], true);
        assert_eq!(value["envHint"], "AKI_API_KEY");
        assert_eq!(value["docUrl"], "https://aki.io/docs");
        assert_eq!(value["modelCount"], 3);
        assert!(value.get("requires_key").is_none());
    }

    #[test]
    fn list_llm_providers_should_return_at_least_seventy_five_entries() {
        assert!(list_llm_providers().len() >= 75);
    }

    #[test]
    fn list_llm_providers_should_put_local_first_and_popular_in_order() {
        let providers = list_llm_providers();

        assert_eq!(providers[0].id, catalog::LOCAL_PROVIDER);
        let popular: Vec<_> = providers
            .iter()
            .filter(|provider| provider.category == LlmProviderCategory::Popular)
            .map(|provider| provider.id.as_str())
            .collect();
        assert_eq!(popular, catalog::POPULAR_PROVIDERS);
        assert_eq!(
            providers
                .iter()
                .filter(|provider| provider.id == catalog::GOOGLE_PROVIDER)
                .count(),
            1
        );
        assert!(!providers
            .iter()
            .any(|provider| provider.id == catalog::LEGACY_GEMINI_PROVIDER));
    }

    #[tokio::test]
    async fn refresh_should_report_an_unreachable_models_dev() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind an ephemeral port");
        let port = listener.local_addr().expect("read the bound port").port();
        drop(listener);

        let error = fetch_snapshot_from(&format!("http://127.0.0.1:{port}/api.json"))
            .await
            .unwrap_err();

        assert!(error.contains("Could not reach models.dev"), "got: {error}");
    }

    #[test]
    fn list_llm_models_should_accept_a_catalog_only_provider() {
        let models = list_llm_models("aki-io".into()).expect("aki-io is supported");

        assert!(!models.is_empty());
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

    #[tokio::test]
    async fn get_llm_key_status_should_be_false_for_an_unknown_provider() {
        let status = get_llm_key_status("bedrock".into())
            .await
            .expect("unknown providers are a normal missing-key case");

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
