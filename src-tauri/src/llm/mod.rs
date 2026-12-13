//! Optional post-transcription cleanup backed by `rig-core`.
//!
//! Cleanup is a separate stage from transcription. Every entry point returns
//! the raw transcript when cleanup is disabled or fails, so dictation never
//! loses text because a provider is misconfigured or offline.

pub(crate) mod catalog;
mod keys;
mod prompt;
mod providers;
mod rig;

use anyhow::{anyhow, bail, Result};

use crate::settings::DictationSettings;

pub(crate) use keys::{get_llm_api_key, set_llm_api_key};
pub(crate) use providers::{model_spec, models_for, LlmModelOption};

use catalog::{AZURE_PROVIDER, LOCAL_PROVIDER};
use rig::CleanupProvider;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LlmProvider {
    id: String,
}

impl LlmProvider {
    pub(crate) fn parse(value: &str) -> Result<Self> {
        let value = value.trim();
        catalog::canonical_id(value).ok_or_else(|| anyhow!("Unknown LLM provider: {value}"))?;
        // Keep the stored id so existing keyring entries (`azure`,
        // `gcp.gemini`) stay valid; only catalog lookups canonicalize.
        Ok(Self {
            id: value.to_string(),
        })
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.id
    }

    fn is_local(&self) -> bool {
        self.id == LOCAL_PROVIDER
    }

    fn is_azure(&self) -> bool {
        self.id == AZURE_PROVIDER
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LlmCleanupConfig {
    pub(crate) provider: LlmProvider,
    pub(crate) model: String,
    pub(crate) base_url: String,
    pub(crate) prompt: String,
    pub(crate) max_tokens: u64,
    pub(crate) temperature: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CleanupOutcome {
    pub(crate) text: String,
    pub(crate) applied: bool,
    pub(crate) warning: Option<String>,
}

pub(crate) fn config_from_settings(settings: &DictationSettings) -> Result<LlmCleanupConfig> {
    config_from_parts(
        &settings.llm_provider,
        &settings.llm_model,
        &settings.llm_base_url,
        &settings.llm_prompt,
        settings.llm_max_tokens,
        settings.llm_temperature,
    )
}

pub(crate) fn config_from_parts(
    provider: &str,
    model: &str,
    base_url: &str,
    prompt: &str,
    max_tokens: u64,
    temperature: f64,
) -> Result<LlmCleanupConfig> {
    let provider = LlmProvider::parse(provider)?;
    let model = validate_model(model)?;
    let base_url = if provider.is_local() {
        validate_local_base_url(base_url)?
    } else if provider.is_azure() {
        validate_azure_base_url(base_url)?
    } else {
        String::new()
    };
    let prompt = validate_prompt(prompt)?;
    let max_tokens = validate_max_tokens(max_tokens)?;
    let temperature = validate_temperature(temperature)?;
    Ok(LlmCleanupConfig {
        provider,
        model,
        base_url,
        prompt,
        max_tokens,
        temperature,
    })
}

pub(crate) fn provider_for(config: &LlmCleanupConfig) -> Result<CleanupProvider> {
    if config.provider.is_local() {
        let local_key = get_llm_api_key(LOCAL_PROVIDER).unwrap_or_else(|error| {
            eprintln!("warning: failed to read the optional local LLM key: {error}");
            None
        });
        return Ok(CleanupProvider::Local(rig::LocalProvider::new(
            config.base_url.clone(),
            config.model.clone(),
            local_key,
            config.prompt.clone(),
            config.max_tokens,
            config.temperature,
        )));
    }

    let provider = config.provider.as_str();
    let key = get_llm_api_key(provider)
        .map_err(anyhow::Error::msg)?
        .ok_or_else(|| anyhow!("No API key for {provider}"))?;
    provider_for_with_key(config, key)
}

fn provider_for_with_key(config: &LlmCleanupConfig, key: String) -> Result<CleanupProvider> {
    let provider = config.provider.as_str();
    if providers::rig_vendor(provider).is_some() {
        return Ok(CleanupProvider::Cloud(rig::CloudProvider::new(
            config.provider.clone(),
            config.model.clone(),
            config.base_url.clone(),
            key,
            config.prompt.clone(),
            config.max_tokens,
            config.temperature,
        )));
    }

    let entry =
        catalog::provider(provider).ok_or_else(|| anyhow!("Unknown LLM provider: {provider}"))?;
    if entry.api.is_empty() {
        bail!("No base URL for {provider}");
    }
    match catalog::wire_format(entry) {
        catalog::WireFormat::OpenAiCompatible => Ok(CleanupProvider::OpenAiCompatible(
            rig::OpenAiCompatibleProvider::cloud(
                provider.to_string(),
                entry.api.clone(),
                config.model.clone(),
                key,
                config.prompt.clone(),
                config.max_tokens,
                config.temperature,
            ),
        )),
        catalog::WireFormat::AnthropicCompatible => Ok(CleanupProvider::AnthropicCompatible(
            rig::AnthropicCompatibleProvider::new(
                provider.to_string(),
                entry.api.clone(),
                config.model.clone(),
                key,
                config.prompt.clone(),
                config.max_tokens,
                config.temperature,
            ),
        )),
        catalog::WireFormat::GeminiNative => {
            bail!("{provider} uses the Gemini wire and is not registered")
        }
    }
}

pub(crate) fn clean_text(raw: &str, config: &LlmCleanupConfig) -> Result<String> {
    let provider = provider_for(config)?;
    let output = provider.clean(raw)?;
    prompt::sanitize_output(raw, &output)
        .ok_or_else(|| anyhow!("LLM cleanup returned empty or implausible output"))
}

pub(crate) fn clean_or_raw(raw: &str, settings: &DictationSettings) -> CleanupOutcome {
    let raw = raw.trim();
    if !settings.llm_cleanup_enabled {
        return CleanupOutcome {
            text: raw.to_string(),
            applied: false,
            warning: None,
        };
    }
    if raw.is_empty() {
        return CleanupOutcome {
            text: String::new(),
            applied: false,
            warning: None,
        };
    }
    if raw.chars().count() > prompt::MAX_INPUT_CHARS {
        return fallback(
            raw,
            format!(
                "transcript is longer than {} characters",
                prompt::MAX_INPUT_CHARS
            ),
        );
    }
    let config = match config_from_settings(settings) {
        Ok(config) => config,
        Err(error) => return fallback(raw, error.to_string()),
    };
    match clean_text(raw, &config) {
        Ok(text) => CleanupOutcome {
            text,
            applied: true,
            warning: None,
        },
        Err(error) => fallback(raw, error.to_string()),
    }
}

/// Returns the part of a cleanup warning that is safe to log.
///
/// Provider errors format the response body after the status (`local 401: ...`).
/// That body is untrusted and may echo request text or credentials, so log only
/// the prefix and keep the transcript and provider response out of the logs.
pub(crate) fn loggable_warning(warning: &str) -> &str {
    warning
        .split_once(':')
        .map_or(warning, |(prefix, _body)| prefix)
}

fn fallback(raw: &str, warning: String) -> CleanupOutcome {
    CleanupOutcome {
        text: raw.to_string(),
        applied: false,
        warning: Some(warning),
    }
}

fn validate_model(model: &str) -> Result<String> {
    let model = model.trim();
    if model.is_empty() {
        bail!("LLM model is required");
    }
    if model.chars().count() > 200 {
        bail!("LLM model is too long");
    }
    if model
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        bail!("LLM model must not contain whitespace or control characters");
    }
    Ok(model.to_string())
}

fn validate_prompt(raw: &str) -> Result<String> {
    let prompt = raw.trim();
    if prompt.is_empty() {
        bail!("LLM cleanup prompt is required");
    }
    if prompt.chars().count() > prompt::MAX_PROMPT_CHARS {
        bail!(
            "LLM cleanup prompt must be at most {} characters",
            prompt::MAX_PROMPT_CHARS
        );
    }
    Ok(prompt.to_string())
}

fn validate_max_tokens(value: u64) -> Result<u64> {
    if !(prompt::MIN_MAX_TOKENS..=prompt::MAX_MAX_TOKENS).contains(&value) {
        bail!(
            "LLM max tokens must be between {} and {}",
            prompt::MIN_MAX_TOKENS,
            prompt::MAX_MAX_TOKENS
        );
    }
    Ok(value)
}

fn validate_temperature(value: f64) -> Result<f64> {
    if !value.is_finite() || !(0.0..=prompt::MAX_TEMPERATURE).contains(&value) {
        bail!(
            "LLM temperature must be between 0 and {}",
            prompt::MAX_TEMPERATURE
        );
    }
    Ok(value)
}

fn validate_local_base_url(raw: &str) -> Result<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("Local endpoint is required");
    }
    let mut url =
        reqwest::Url::parse(raw).map_err(|_| anyhow!("Local endpoint is not a valid URL"))?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("Local endpoint must use http or https");
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("Local endpoint must not include credentials");
    }
    if url.query().is_some() {
        bail!("Local endpoint must not include a query string");
    }
    if url.fragment().is_some() {
        bail!("Local endpoint must not include a fragment");
    }
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("Local endpoint must include a host"))?;
    let host_without_brackets = host.trim_start_matches('[').trim_end_matches(']');
    let is_loopback = host.eq_ignore_ascii_case("localhost")
        || host_without_brackets
            .parse::<std::net::IpAddr>()
            .map(|address| address.is_loopback())
            .unwrap_or(false);
    if url.scheme() == "http" && !is_loopback {
        bail!("Local endpoint must use https for a non-loopback host");
    }
    let path = url.path().trim_end_matches('/').to_string();
    let path = if path.is_empty() {
        "/v1".to_string()
    } else {
        path
    };
    url.set_path(&path);
    Ok(url.to_string().trim_end_matches('/').to_string())
}

fn validate_azure_base_url(raw: &str) -> Result<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("Azure endpoint is required");
    }
    let mut url =
        reqwest::Url::parse(raw).map_err(|_| anyhow!("Azure endpoint is not a valid URL"))?;
    if url.scheme() != "https" {
        bail!("Azure endpoint must use https");
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("Azure endpoint must not include credentials");
    }
    if url.query().is_some() {
        bail!("Azure endpoint must not include a query string");
    }
    if url.fragment().is_some() {
        bail!("Azure endpoint must not include a fragment");
    }
    if url.host_str().is_none() {
        bail!("Azure endpoint must include a host");
    }
    if !url.path().trim_end_matches('/').is_empty() {
        bail!("Azure endpoint must be the resource endpoint without a path");
    }
    url.set_path("");
    Ok(url.to_string().trim_end_matches('/').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DEFAULT_LLM_PROMPT;

    fn config_from_parts_for_test(
        provider: &str,
        model: &str,
        base_url: &str,
    ) -> Result<LlmCleanupConfig> {
        config_from_parts(provider, model, base_url, DEFAULT_LLM_PROMPT, 1024, 0.0)
    }

    #[test]
    fn provider_parse_should_accept_only_the_supported_values() {
        assert_eq!(LlmProvider::parse("local").unwrap().as_str(), "local");
        assert_eq!(LlmProvider::parse("openai").unwrap().as_str(), "openai");
        assert_eq!(LlmProvider::parse("groq").unwrap().as_str(), "groq");
        assert_eq!(
            LlmProvider::parse("gcp.gemini").unwrap().as_str(),
            "gcp.gemini"
        );
        assert!(LlmProvider::parse("bedrock").is_err());
    }

    #[test]
    fn provider_parse_should_accept_a_catalog_only_provider() {
        assert_eq!(LlmProvider::parse("aki-io").unwrap().as_str(), "aki-io");
    }

    #[test]
    fn provider_for_should_keep_registered_vendors_on_the_cloud_path() {
        for provider in ["openai", "groq", "minimax", "google"] {
            let config = config_from_parts_for_test(provider, "model", "").unwrap();
            let cleanup = provider_for_with_key(&config, "test-key".into()).unwrap();

            assert!(
                matches!(cleanup, CleanupProvider::Cloud(_)),
                "{provider} should use the rig cloud driver"
            );
        }
    }

    #[test]
    fn provider_for_should_route_unregistered_openai_compatible_providers() {
        let config = config_from_parts_for_test("aki-io", "model", "").unwrap();

        assert!(matches!(
            provider_for_with_key(&config, "key".into()).unwrap(),
            CleanupProvider::OpenAiCompatible(_)
        ));
    }

    #[test]
    fn provider_for_should_route_anthropic_compatible_providers() {
        let config = config_from_parts_for_test("freemodel", "model", "").unwrap();

        assert!(matches!(
            provider_for_with_key(&config, "key".into()).unwrap(),
            CleanupProvider::AnthropicCompatible(_)
        ));
    }

    #[test]
    fn provider_for_should_route_the_local_provider_without_a_key() {
        let config =
            config_from_parts_for_test("local", "model", "http://localhost:11434/v1").unwrap();

        assert!(matches!(
            provider_for(&config).unwrap(),
            CleanupProvider::Local(_)
        ));
    }

    #[test]
    fn config_from_parts_should_ignore_settings_base_url_for_registry_providers() {
        let config =
            config_from_parts_for_test("aki-io", "model", "http://evil.example/v1").unwrap();

        assert_eq!(config.base_url, "");
    }

    #[test]
    fn config_from_parts_should_reject_an_unknown_provider() {
        let error = config_from_parts_for_test("bedrock", "model", "http://localhost:11434/v1")
            .unwrap_err();
        assert!(error.to_string().contains("Unknown LLM provider"));
    }

    #[test]
    fn config_from_parts_should_require_a_model() {
        let error =
            config_from_parts_for_test("local", " ", "http://localhost:11434/v1").unwrap_err();
        assert!(error.to_string().contains("model is required"));
    }

    #[test]
    fn config_from_parts_should_reject_http_for_a_non_loopback_host() {
        let error = config_from_parts_for_test("local", "model", "http://192.168.1.5:11434/v1")
            .unwrap_err();
        assert!(error.to_string().contains("https"));
    }

    #[test]
    fn config_from_parts_should_reject_credentials_in_the_local_url() {
        let error =
            config_from_parts_for_test("local", "model", "http://user:pass@localhost:11434/v1")
                .unwrap_err();
        assert!(error.to_string().contains("credentials"));
    }

    #[test]
    fn config_from_parts_should_reject_a_query_string() {
        let error =
            config_from_parts_for_test("local", "model", "http://localhost:11434/v1?token=x")
                .unwrap_err();
        assert!(error.to_string().contains("query"));
    }

    #[test]
    fn config_from_parts_should_reject_a_fragment() {
        let error =
            config_from_parts_for_test("local", "model", "http://localhost:11434/v1#fragment")
                .unwrap_err();
        assert!(error.to_string().contains("fragment"));
    }

    #[test]
    fn config_from_parts_should_normalize_a_local_base_url() {
        let config =
            config_from_parts_for_test("local", " qwen2.5:7b ", "http://localhost:11434").unwrap();
        assert_eq!(config.model, "qwen2.5:7b");
        assert_eq!(config.base_url, "http://localhost:11434/v1");
    }

    #[test]
    fn config_from_parts_should_accept_http_on_ipv6_loopback() {
        let config = config_from_parts_for_test("local", "model", "http://[::1]:11434/v1")
            .expect("loopback URL");
        assert_eq!(config.base_url, "http://[::1]:11434/v1");
    }

    #[test]
    fn config_from_parts_should_ignore_the_base_url_for_non_azure_cloud_providers() {
        let config =
            config_from_parts_for_test("openai", "gpt-4o-mini", "http://evil.example/v1").unwrap();
        assert_eq!(config.base_url, "");
    }

    #[test]
    fn config_from_parts_should_accept_every_supported_provider() {
        for provider in providers::provider_ids() {
            let base_url = match provider {
                LOCAL_PROVIDER => "http://localhost:11434/v1",
                AZURE_PROVIDER => "https://example.openai.azure.com",
                _ => "",
            };
            let config = config_from_parts_for_test(provider, "model", base_url)
                .unwrap_or_else(|error| panic!("{provider}: {error}"));

            assert_eq!(config.provider.as_str(), provider);
        }
    }

    #[test]
    fn config_from_parts_should_require_an_azure_endpoint() {
        let error = config_from_parts_for_test("azure", "deployment", "").unwrap_err();

        assert!(error.to_string().contains("Azure endpoint is required"));
    }

    #[test]
    fn config_from_parts_should_require_https_for_azure() {
        let error =
            config_from_parts_for_test("azure", "deployment", "http://example.openai.azure.com")
                .unwrap_err();

        assert!(error.to_string().contains("https"));
    }

    #[test]
    fn config_from_parts_should_reject_an_azure_path() {
        let error = config_from_parts_for_test(
            "azure",
            "deployment",
            "https://example.openai.azure.com/openai/deployments",
        )
        .unwrap_err();

        assert!(error.to_string().contains("without a path"));
    }

    #[test]
    fn config_from_parts_should_normalize_an_azure_endpoint() {
        let config =
            config_from_parts_for_test("azure", "deployment", "https://example.openai.azure.com/")
                .unwrap();

        assert_eq!(config.base_url, "https://example.openai.azure.com");
    }

    #[test]
    fn config_from_parts_should_normalize_the_prompt_and_keep_generation_settings() {
        let config = config_from_parts(
            "local",
            "model",
            "http://localhost:11434/v1",
            "  Edit carefully.  ",
            512,
            0.4,
        )
        .unwrap();

        assert_eq!(config.prompt, "Edit carefully.");
        assert_eq!(config.max_tokens, 512);
        assert_eq!(config.temperature, 0.4);
    }

    #[test]
    fn config_from_parts_should_reject_an_empty_prompt() {
        let error = config_from_parts(
            "local",
            "model",
            "http://localhost:11434/v1",
            " \n ",
            512,
            0.0,
        )
        .unwrap_err();
        assert!(error.to_string().contains("prompt is required"));
    }

    #[test]
    fn config_from_parts_should_reject_an_overlong_prompt() {
        let prompt = "x".repeat(prompt::MAX_PROMPT_CHARS + 1);
        let error = config_from_parts(
            "local",
            "model",
            "http://localhost:11434/v1",
            &prompt,
            512,
            0.0,
        )
        .unwrap_err();
        assert!(error.to_string().contains("at most"));
    }

    #[test]
    fn config_from_parts_should_reject_out_of_range_generation_settings() {
        let max_tokens_error = config_from_parts(
            "local",
            "model",
            "http://localhost:11434/v1",
            "prompt",
            prompt::MIN_MAX_TOKENS - 1,
            0.0,
        )
        .unwrap_err();
        assert!(max_tokens_error.to_string().contains("max tokens"));

        let temperature_error = config_from_parts(
            "local",
            "model",
            "http://localhost:11434/v1",
            "prompt",
            512,
            prompt::MAX_TEMPERATURE + 0.1,
        )
        .unwrap_err();
        assert!(temperature_error.to_string().contains("temperature"));
    }

    #[test]
    fn config_from_settings_should_use_the_requested_prompt_and_generation_settings() {
        let settings = DictationSettings {
            llm_provider: "local".into(),
            llm_model: "model".into(),
            llm_base_url: "http://localhost:11434/v1".into(),
            llm_prompt: "Custom prompt.".into(),
            llm_max_tokens: 512,
            llm_temperature: 0.5,
            ..DictationSettings::default()
        };

        let config = config_from_settings(&settings).unwrap();

        assert_eq!(config.prompt, "Custom prompt.");
        assert_eq!(config.max_tokens, 512);
        assert_eq!(config.temperature, 0.5);
    }

    #[test]
    fn clean_or_raw_should_trim_raw_text_when_disabled() {
        let settings = DictationSettings::default();
        let outcome = clean_or_raw("  hello  ", &settings);

        assert_eq!(outcome.text, "hello");
        assert!(!outcome.applied);
        assert_eq!(outcome.warning, None);
    }

    #[test]
    fn clean_or_raw_should_fail_closed_when_the_input_is_too_long() {
        let settings = DictationSettings {
            llm_cleanup_enabled: true,
            ..DictationSettings::default()
        };
        let raw = "x".repeat(prompt::MAX_INPUT_CHARS + 1);
        let outcome = clean_or_raw(&raw, &settings);

        assert_eq!(outcome.text, raw);
        assert!(!outcome.applied);
        assert!(outcome.warning.unwrap().contains("longer than"));
    }

    #[test]
    fn clean_or_raw_should_fail_closed_when_the_prompt_is_empty() {
        let settings = DictationSettings {
            llm_cleanup_enabled: true,
            llm_provider: "local".into(),
            llm_model: "model".into(),
            llm_prompt: "  ".into(),
            ..DictationSettings::default()
        };
        let outcome = clean_or_raw("hello", &settings);

        assert_eq!(outcome.text, "hello");
        assert!(!outcome.applied);
        assert!(outcome.warning.unwrap().contains("prompt is required"));
    }

    #[test]
    fn clean_or_raw_should_fail_closed_when_the_config_is_invalid() {
        let settings = DictationSettings {
            llm_cleanup_enabled: true,
            llm_provider: "local".into(),
            llm_model: String::new(),
            ..DictationSettings::default()
        };
        let outcome = clean_or_raw("hello", &settings);

        assert_eq!(outcome.text, "hello");
        assert!(!outcome.applied);
        assert!(outcome.warning.unwrap().contains("model is required"));
    }

    #[test]
    fn loggable_warning_should_strip_provider_response_bodies() {
        assert_eq!(
            loggable_warning("local 401: {\"error\":\"secret\"}"),
            "local 401"
        );
        assert_eq!(
            loggable_warning("No API key for openai"),
            "No API key for openai"
        );
    }
}
