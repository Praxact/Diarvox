//! LLM API keys in Windows Credential Manager.
//!
//! The service name is deliberately separate from the Whisper service so
//! deleting or replacing an LLM key cannot affect transcription credentials.

use keyring::Entry;

use super::providers::is_supported_provider;

pub(crate) const KEYRING_SERVICE: &str = "com.localdictation.llm";

pub(crate) fn allowed_provider(provider: &str) -> bool {
    is_supported_provider(provider)
}

fn keyring_entry(provider: &str) -> Result<Entry, String> {
    Entry::new(KEYRING_SERVICE, provider).map_err(|error| error.to_string())
}

pub(crate) fn get_llm_api_key(provider: &str) -> Option<String> {
    if !allowed_provider(provider) {
        return None;
    }
    let key = keyring_entry(provider).ok()?.get_password().ok()?;
    (!key.is_empty()).then_some(key)
}

pub(crate) fn has_llm_api_key(provider: &str) -> bool {
    get_llm_api_key(provider).is_some()
}

pub(crate) fn set_llm_api_key(provider: &str, key: &str) -> Result<(), String> {
    if !allowed_provider(provider) {
        return Err(format!("Unknown LLM provider: {provider}"));
    }
    let entry = keyring_entry(provider)?;
    let key = key.trim();
    if key.is_empty() {
        let _ = entry.delete_password();
        Ok(())
    } else {
        entry.set_password(key).map_err(|error| error.to_string())
    }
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
