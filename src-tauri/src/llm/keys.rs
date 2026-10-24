//! LLM API key lookup backed by the shared provider credential store.
//!
//! The shared store is intentionally keyed by provider, not by feature, so a
//! provider used for both STT and cleanup only needs one key.

use super::providers::is_supported_provider;
use crate::provider_keys;

pub(crate) fn allowed_provider(provider: &str) -> bool {
    is_supported_provider(provider)
}

pub(crate) fn get_llm_api_key(provider: &str) -> Option<String> {
    if !allowed_provider(provider) {
        return None;
    }
    provider_keys::get_provider_key(provider)
}

pub(crate) fn has_llm_api_key(provider: &str) -> bool {
    get_llm_api_key(provider).is_some()
}

pub(crate) fn set_llm_api_key(provider: &str, key: &str) -> Result<(), String> {
    if !allowed_provider(provider) {
        return Err(format!("Unknown LLM provider: {provider}"));
    }
    provider_keys::set_provider_key(provider, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_provider_should_accept_only_the_supported_providers() {
        assert!(allowed_provider("local"));
        assert!(allowed_provider("openai"));
        assert!(allowed_provider("groq"));
        assert!(allowed_provider("mira"));
        assert!(allowed_provider("gcp.gemini"));
        assert!(!allowed_provider("bedrock"));
        assert!(!allowed_provider(""));
    }
}
