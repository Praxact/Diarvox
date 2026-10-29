//! Provider API keys in Windows Credential Manager.
//!
//! STT and LLM cleanup share one key per provider. Providers that appear in
//! both catalogs (Groq, OpenAI, OpenRouter) accept the same API key for audio
//! transcription and chat completions, so asking for it twice is unnecessary.
//!
//! The shared service is authoritative. Legacy feature-scoped entries are read
//! only when the shared entry is absent, then migrated on first use. When both
//! legacy entries exist, the LLM key wins so cleanup behavior is preserved.
//! Explicit writes and deletes clear the legacy entries.

use keyring::Entry;

pub(crate) const KEYRING_SERVICE: &str = "com.localdictation.providers";
const LEGACY_LLM_SERVICE: &str = "com.localdictation.llm";
const LEGACY_WHISPER_SERVICE: &str = "com.localdictation.whisper";

fn keyring_entry(service: &str, provider: &str) -> Result<Entry, String> {
    Entry::new(service, provider).map_err(|error| error.to_string())
}

fn read_key(service: &str, provider: &str) -> Option<String> {
    let key = keyring_entry(service, provider).ok()?.get_password().ok()?;
    (!key.is_empty()).then_some(key)
}

fn write_key(service: &str, provider: &str, key: &str) -> Result<(), String> {
    keyring_entry(service, provider)?
        .set_password(key)
        .map_err(|error| error.to_string())
}

fn delete_key(service: &str, provider: &str) {
    if let Ok(entry) = keyring_entry(service, provider) {
        let _ = entry.delete_password();
    }
}

fn migration_key(llm: Option<String>, whisper: Option<String>) -> Option<String> {
    llm.or(whisper)
}

fn legacy_key(provider: &str) -> Option<String> {
    migration_key(
        read_key(LEGACY_LLM_SERVICE, provider),
        read_key(LEGACY_WHISPER_SERVICE, provider),
    )
}

/// Returns the stored provider key, migrating a legacy feature-scoped entry.
pub(crate) fn get_provider_key(provider: &str) -> Option<String> {
    let provider = provider.trim();
    if provider.is_empty() {
        return None;
    }
    if let Some(key) = read_key(KEYRING_SERVICE, provider) {
        return Some(key);
    }
    let key = legacy_key(provider)?;
    let _ = write_key(KEYRING_SERVICE, provider, &key);
    Some(key)
}

pub(crate) fn has_provider_key(provider: &str) -> bool {
    get_provider_key(provider).is_some()
}

/// Returns the last four characters of a key for a non-secret UI hint.
/// `None` for empty, whitespace-only, or too-short keys.
pub(crate) fn last_four(key: &str) -> Option<String> {
    let key = key.trim();
    if key.chars().count() < 8 {
        return None;
    }
    let reversed_tail: String = key.chars().rev().take(4).collect();
    Some(reversed_tail.chars().rev().collect())
}

/// Stores or deletes the shared provider key. Empty `key` deletes it for both
/// transcription and cleanup.
pub(crate) fn set_provider_key(provider: &str, key: &str) -> Result<(), String> {
    let provider = provider.trim();
    if provider.is_empty() {
        return Err("Provider is required".into());
    }
    let key = key.trim();
    if key.is_empty() {
        delete_key(KEYRING_SERVICE, provider);
        delete_key(LEGACY_LLM_SERVICE, provider);
        delete_key(LEGACY_WHISPER_SERVICE, provider);
        return Ok(());
    }
    write_key(KEYRING_SERVICE, provider, key)?;
    delete_key(LEGACY_LLM_SERVICE, provider);
    delete_key(LEGACY_WHISPER_SERVICE, provider);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_prefers_llm_then_whisper() {
        assert_eq!(
            migration_key(Some("llm".into()), Some("whisper".into())).as_deref(),
            Some("llm")
        );
        assert_eq!(
            migration_key(None, Some("whisper".into())).as_deref(),
            Some("whisper")
        );
        assert_eq!(migration_key(None, None), None);
    }

    #[test]
    fn set_provider_key_should_reject_an_empty_provider() {
        assert!(set_provider_key(" ", "secret").is_err());
    }

    #[test]
    fn last_four_should_return_the_tail() {
        assert_eq!(last_four("gsk_1234567890").as_deref(), Some("7890"));
    }

    #[test]
    fn last_four_should_return_the_tail_at_the_minimum_length() {
        assert_eq!(last_four("abcd1234").as_deref(), Some("1234"));
    }

    #[test]
    fn last_four_should_return_none_for_short_keys() {
        assert_eq!(last_four("abcd123"), None);
    }

    #[test]
    fn last_four_should_return_none_for_blank_keys() {
        assert_eq!(last_four("   "), None);
    }
}
