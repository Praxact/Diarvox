//! Provider model discovery: asks each cloud vendor which speech-to-text
//! models the saved key can actually use.
//!
//! The curated catalog stays authoritative for ordering and defaults. This
//! module only reports what the provider advertises today, plus the shutdown
//! date OpenAI publishes on `/v1/models`.

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

const TIMEOUT: Duration = Duration::from_secs(10);

/// Longest model ID we accept from a provider response.
const MAX_ID_LEN: usize = 128;

/// One speech-to-text model a provider currently advertises.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct CloudSttModel {
    pub id: String,
    /// ISO date the provider will retire it, when announced (OpenAI only).
    pub shutdown_date: Option<String>,
}

/// Asks the provider for its catalog and keeps only speech-to-text entries.
pub(crate) async fn discover_cloud_stt_models(
    provider: &str,
    api_key: &str,
) -> Result<Vec<CloudSttModel>, String> {
    let (url, parse): (&str, fn(&Value) -> Vec<CloudSttModel>) = match provider {
        "openai" => ("https://api.openai.com/v1/models", parse_openai_models),
        "groq" => ("https://api.groq.com/openai/v1/models", parse_groq_models),
        "openrouter" => (
            "https://openrouter.ai/api/v1/models?output_modalities=transcription",
            parse_openrouter_models,
        ),
        other => return Err(format!("Model discovery is not available for {other}")),
    };

    let response = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?
        .get(url)
        .bearer_auth(api_key)
        .send()
        .await
        .map_err(|e| format!("Could not reach {provider}: {e}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "{provider} rejected the model list (HTTP {})",
            status.as_u16()
        ));
    }

    let body: Value = response
        .json()
        .await
        .map_err(|e| format!("{provider} sent an unreadable model list: {e}"))?;

    Ok(normalize(parse(&body)))
}

/// Sorts by ID and drops duplicates plus anything that is not a plausible
/// model ID. Providers should not send junk, but these IDs reach an allow-list
/// and the UI, so the check stays.
fn normalize(mut models: Vec<CloudSttModel>) -> Vec<CloudSttModel> {
    models.retain(|model| is_safe_model_id(&model.id));
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    models
}

/// Model IDs use letters, digits, `-`, `_`, `.` and `/` (OpenRouter slugs).
/// `..` is refused so a provider-controlled ID can never look like a path.
pub(crate) fn is_safe_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
}

/// `{ data: [{ id, shutdown_date }] }` — no modality field, so the audio
/// families are kept by name.
fn parse_openai_models(body: &Value) -> Vec<CloudSttModel> {
    entries(body)
        .filter_map(|entry| model_of(entry, is_openai_audio_model))
        .collect()
}

/// Groq exposes an `active` flag but no modality, so filter by name.
fn parse_groq_models(body: &Value) -> Vec<CloudSttModel> {
    entries(body)
        .filter(|entry| entry.get("active").and_then(Value::as_bool).unwrap_or(true))
        .filter_map(|entry| model_of(entry, is_groq_audio_model))
        .collect()
}

/// The request already filtered to `output_modalities=transcription`.
fn parse_openrouter_models(body: &Value) -> Vec<CloudSttModel> {
    entries(body)
        .filter_map(|entry| model_of(entry, |_| true))
        .collect()
}

/// Builds one model from a `data` entry, keeping it only when `keep` accepts
/// its ID. Providers that do not announce a shutdown date simply omit it.
fn model_of(entry: &Value, keep: fn(&str) -> bool) -> Option<CloudSttModel> {
    let id = id_of(entry)?;
    keep(id).then(|| CloudSttModel {
        id: id.to_owned(),
        shutdown_date: entry
            .get("shutdown_date")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn entries(body: &Value) -> impl Iterator<Item = &Value> {
    body.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn id_of(entry: &Value) -> Option<&str> {
    entry.get("id").and_then(Value::as_str)
}

fn is_openai_audio_model(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id.contains("whisper") || id.contains("transcribe")
}

fn is_groq_audio_model(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id.starts_with("whisper") || id.starts_with("distil-whisper")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ids(models: &[CloudSttModel]) -> Vec<&str> {
        models.iter().map(|model| model.id.as_str()).collect()
    }

    #[test]
    fn openai_should_keep_audio_models_and_their_shutdown_dates() {
        let body = json!({
            "object": "list",
            "data": [
                { "id": "gpt-6-luna", "object": "model", "shutdown_date": null },
                { "id": "whisper-1", "object": "model", "shutdown_date": "2027-02-26" },
                { "id": "gpt-transcribe", "object": "model", "shutdown_date": null },
                { "id": "gpt-4o-transcribe-diarize", "object": "model", "shutdown_date": "2027-02-26" },
                { "id": "text-embedding-3-small", "object": "model" }
            ]
        });

        let models = normalize(parse_openai_models(&body));

        assert_eq!(
            ids(&models),
            ["gpt-4o-transcribe-diarize", "gpt-transcribe", "whisper-1"]
        );
        let whisper = models
            .iter()
            .find(|model| model.id == "whisper-1")
            .expect("whisper-1 kept");
        assert_eq!(whisper.shutdown_date.as_deref(), Some("2027-02-26"));
    }

    #[test]
    fn groq_should_keep_active_whisper_models_only() {
        let body = json!({
            "object": "list",
            "data": [
                { "id": "whisper-large-v3", "active": true },
                { "id": "whisper-large-v3-turbo", "active": true },
                { "id": "distil-whisper-large-v3-en", "active": true },
                { "id": "whisper-retired", "active": false },
                { "id": "llama-3.1-8b-instant", "active": true }
            ]
        });

        let models = normalize(parse_groq_models(&body));

        assert_eq!(
            ids(&models),
            [
                "distil-whisper-large-v3-en",
                "whisper-large-v3",
                "whisper-large-v3-turbo"
            ]
        );
    }

    #[test]
    fn openrouter_should_trust_the_transcription_filter() {
        let body = json!({
            "data": [
                { "id": "openai/whisper-1" },
                { "id": "openai/gpt-4o-transcribe" }
            ]
        });

        let models = normalize(parse_openrouter_models(&body));

        assert_eq!(
            ids(&models),
            ["openai/gpt-4o-transcribe", "openai/whisper-1"]
        );
    }

    #[test]
    fn normalize_should_drop_duplicates_and_unsafe_ids() {
        let models = normalize(vec![
            CloudSttModel {
                id: "gpt-transcribe".into(),
                shutdown_date: None,
            },
            CloudSttModel {
                id: "gpt-transcribe".into(),
                shutdown_date: Some("2027-02-26".into()),
            },
            CloudSttModel {
                id: "evil model; rm -rf /".into(),
                shutdown_date: None,
            },
            CloudSttModel {
                id: String::new(),
                shutdown_date: None,
            },
        ]);

        assert_eq!(ids(&models), ["gpt-transcribe"]);
    }

    #[test]
    fn safe_model_id_should_accept_real_ids_and_reject_junk() {
        for id in [
            "gpt-transcribe",
            "openai/whisper-1",
            "whisper-large-v3-turbo",
            "x",
        ] {
            assert!(is_safe_model_id(id), "{id} should be safe");
        }
        for id in [
            "",
            " ",
            "a b",
            "a;b",
            "a\nb",
            "../etc/passwd",
            &"x".repeat(129),
        ] {
            assert!(!is_safe_model_id(id), "{id:?} should be rejected");
        }
    }

    #[test]
    fn unknown_provider_should_fail_before_any_request() {
        let error = crate::rig_support::block_on(discover_cloud_stt_models("bedrock", "key"))
            .expect("runtime should build")
            .expect_err("bedrock has no discovery endpoint");
        assert!(error.contains("bedrock"), "got: {error}");
    }
}
