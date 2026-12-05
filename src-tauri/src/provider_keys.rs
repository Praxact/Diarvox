//! Provider API keys in Windows Credential Manager.
//!
//! STT and LLM cleanup share one key per provider. Providers that appear in
//! both catalogs (Groq, OpenAI, OpenRouter) accept the same API key for audio
//! transcription and chat completions, so asking for it twice is unnecessary.
//!
//! The shared service is authoritative. The pre-rename shared service and
//! legacy feature-scoped entries are read only when the shared entry is
//! absent, then migrated on first use. When several legacy entries exist, the
//! pre-rename shared entry wins, then the LLM key, so cleanup behavior is
//! preserved. Explicit writes and deletes clear every legacy entry.

use keyring::Entry;

pub(crate) const KEYRING_SERVICE: &str = "com.diarvox.providers";
const LEGACY_PROVIDERS_SERVICE: &str = "com.localdictation.providers";
const LEGACY_LLM_SERVICE: &str = "com.localdictation.llm";
const LEGACY_WHISPER_SERVICE: &str = "com.localdictation.whisper";

fn keyring_entry(service: &str, provider: &str) -> Result<Entry, String> {
    Entry::new(service, provider).map_err(keyring_error)
}

/// Appends Linux-specific guidance to keyring failures: `keyring` uses the
/// Secret Service there, so a missing GNOME Keyring/KWallet is actionable
/// rather than a generic D-Bus error.
fn keyring_error(error: keyring::Error) -> String {
    #[cfg(target_os = "linux")]
    {
        format!(
            "{error}. API keys require a running Secret Service (GNOME Keyring or KWallet) on Linux."
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        error.to_string()
    }
}

fn read_key(service: &str, provider: &str) -> Option<String> {
    let key = keyring_entry(service, provider).ok()?.get_password().ok()?;
    (!key.is_empty()).then_some(key)
}

fn write_key(service: &str, provider: &str, key: &str) -> Result<(), String> {
    keyring_entry(service, provider)?
        .set_password(key)
        .map_err(keyring_error)
}

fn delete_key(service: &str, provider: &str) {
    if let Ok(entry) = keyring_entry(service, provider) {
        let _ = entry.delete_password();
    }
}

fn migration_key(
    providers: Option<String>,
    llm: Option<String>,
    whisper: Option<String>,
) -> Option<String> {
    providers.or(llm).or(whisper)
}

fn legacy_key(provider: &str) -> Option<String> {
    migration_key(
        read_key(LEGACY_PROVIDERS_SERVICE, provider),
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

/// Provider ids are lowercase, dot/underscore/hyphen separated, at most 64
/// characters. The keyring stays generic, so this does not require catalog
/// membership.
fn valid_provider_id(provider: &str) -> bool {
    let mut chars = provider.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    provider.len() <= 64
        && chars.all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || matches!(character, '.' | '_' | '-')
        })
}

/// Stores or deletes the shared provider key. Empty `key` deletes it for both
/// transcription and cleanup.
pub(crate) fn set_provider_key(provider: &str, key: &str) -> Result<(), String> {
    let provider = provider.trim();
    if provider.is_empty() {
        return Err("Provider is required".into());
    }
    if !valid_provider_id(provider) {
        return Err(format!("Invalid provider id: {provider}"));
    }
    let key = key.trim();
    if key.is_empty() {
        delete_key(KEYRING_SERVICE, provider);
        delete_key(LEGACY_PROVIDERS_SERVICE, provider);
        delete_key(LEGACY_LLM_SERVICE, provider);
        delete_key(LEGACY_WHISPER_SERVICE, provider);
        return Ok(());
    }
    write_key(KEYRING_SERVICE, provider, key)?;
    delete_key(LEGACY_PROVIDERS_SERVICE, provider);
    delete_key(LEGACY_LLM_SERVICE, provider);
    delete_key(LEGACY_WHISPER_SERVICE, provider);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_prefers_providers_then_llm_then_whisper() {
        assert_eq!(
            migration_key(
                Some("providers".into()),
                Some("llm".into()),
                Some("whisper".into())
            )
            .as_deref(),
            Some("providers")
        );
        assert_eq!(
            migration_key(None, Some("llm".into()), Some("whisper".into())).as_deref(),
            Some("llm")
        );
        assert_eq!(
            migration_key(None, None, Some("whisper".into())).as_deref(),
            Some("whisper")
        );
        assert_eq!(migration_key(None, None, None), None);
    }

    #[test]
    fn set_provider_key_should_reject_an_empty_provider() {
        assert!(set_provider_key(" ", "secret").is_err());
    }

    #[test]
    fn provider_id_validation_should_accept_catalog_ids() {
        assert!(valid_provider_id("local"));
        assert!(valid_provider_id("gcp.gemini"));
        assert!(valid_provider_id("aki-io"));
        assert!(valid_provider_id(&"a".repeat(64)));
    }

    #[test]
    fn provider_id_validation_should_reject_invalid_ids() {
        assert!(!valid_provider_id(""));
        assert!(!valid_provider_id("bad id!"));
        assert!(!valid_provider_id("OpenAI"));
        assert!(!valid_provider_id(&"a".repeat(65)));
    }

    #[test]
    fn set_provider_key_should_reject_an_invalid_provider_id() {
        let error = set_provider_key("bad id!", "secret").unwrap_err();

        assert!(error.contains("Invalid provider id"), "got: {error}");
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
