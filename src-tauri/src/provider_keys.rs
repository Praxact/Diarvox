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
const LEGACY_SERVICES: [&str; 3] = [
    LEGACY_PROVIDERS_SERVICE,
    LEGACY_LLM_SERVICE,
    LEGACY_WHISPER_SERVICE,
];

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

fn read_key(service: &str, provider: &str) -> Result<Option<String>, String> {
    let entry = keyring_entry(service, provider)?;
    match entry.get_password() {
        Ok(key) if key.is_empty() => Ok(None),
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(keyring_error(error)),
    }
}

fn write_key(service: &str, provider: &str, key: &str) -> Result<(), String> {
    keyring_entry(service, provider)?
        .set_password(key)
        .map_err(keyring_error)
}

fn delete_key(service: &str, provider: &str) -> Result<(), String> {
    match keyring_entry(service, provider)?.delete_password() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(keyring_error(error)),
    }
}

fn first_legacy_key(
    mut read: impl FnMut(&str) -> Result<Option<String>, String>,
) -> Result<Option<String>, String> {
    for service in LEGACY_SERVICES {
        if let Some(key) = read(service)? {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

fn legacy_key(provider: &str) -> Result<Option<String>, String> {
    first_legacy_key(|service| read_key(service, provider))
}

/// Returns the stored provider key, migrating a legacy feature-scoped entry.
pub(crate) fn get_provider_key(provider: &str) -> Result<Option<String>, String> {
    let provider = provider.trim();
    if provider.is_empty() {
        return Ok(None);
    }
    if let Some(key) = read_key(KEYRING_SERVICE, provider)? {
        return Ok(Some(key));
    }
    let Some(key) = legacy_key(provider)? else {
        return Ok(None);
    };
    if let Err(error) = write_key(KEYRING_SERVICE, provider, &key) {
        eprintln!("warning: failed to migrate provider key: {error}");
    }
    Ok(Some(key))
}

pub(crate) fn has_provider_key(provider: &str) -> Result<bool, String> {
    get_provider_key(provider).map(|key| key.is_some())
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
        delete_key(KEYRING_SERVICE, provider)?;
        for service in LEGACY_SERVICES {
            delete_key(service, provider)?;
        }
        return Ok(());
    }
    write_key(KEYRING_SERVICE, provider, key)?;
    for service in LEGACY_SERVICES {
        if let Err(error) = delete_key(service, provider) {
            eprintln!("warning: failed to clear a legacy provider key: {error}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn first_legacy_key_should_return_the_first_match_without_reading_later_services() {
        let reads = RefCell::new(Vec::new());

        let key = first_legacy_key(|service| {
            reads.borrow_mut().push(service.to_string());
            Ok((service == LEGACY_LLM_SERVICE).then(|| "llm".to_string()))
        })
        .expect("legacy read succeeds");

        assert_eq!(key.as_deref(), Some("llm"));
        assert_eq!(
            *reads.borrow(),
            vec![
                LEGACY_PROVIDERS_SERVICE.to_string(),
                LEGACY_LLM_SERVICE.to_string()
            ]
        );
    }

    #[test]
    fn first_legacy_key_should_stop_on_the_first_read_error() {
        let reads = RefCell::new(0usize);

        let error = first_legacy_key(|_| {
            *reads.borrow_mut() += 1;
            Err("keyring unavailable".to_string())
        })
        .expect_err("read errors must be surfaced");

        assert_eq!(error, "keyring unavailable");
        assert_eq!(*reads.borrow(), 1);
    }

    #[test]
    fn first_legacy_key_should_check_all_services_when_none_match() {
        let reads = RefCell::new(Vec::new());

        let key = first_legacy_key(|service| {
            reads.borrow_mut().push(service.to_string());
            Ok(None)
        })
        .expect("legacy read succeeds");

        assert_eq!(key, None);
        assert_eq!(
            *reads.borrow(),
            LEGACY_SERVICES
                .iter()
                .map(|service| service.to_string())
                .collect::<Vec<_>>()
        );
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
