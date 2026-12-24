//! Cloud transcription: the metered-model gate plus two transports.
//!
//! Groq and OpenAI go through `rig-core` for plain text; the timestamped
//! segment path uses their verbose-JSON multipart endpoint. OpenRouter stays
//! on the hand-written multipart path: rig's JSON route rejects a top-level
//! prompt, and the path could not be verified against a funded OpenRouter
//! account. Keeping the existing transport avoids shipping both regressions
//! untested.
//!
//! Cloud paths carry neither the GPU probe nor the memory gate.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use rig_core::providers::{groq, openai};
use rig_core::transcription::{TranscriptionRequest, TranscriptionRequestBuilder};

use super::catalog::is_allowed_model;
use super::discovery::is_safe_model_id;
use super::output::write_temp_wav_16k;
use super::process::transcribe_timeout;
use super::WhisperSegment;
use crate::rig_support::{block_on, provider_error};
use crate::settings::GpuProbeMode;
use crate::temp_guard::remove_on_drop;

/// The app feeds every backend 16 kHz mono samples.
const SAMPLE_RATE: f32 = 16_000.0;

/// Models a provider advertised through its own `/models` endpoint this
/// session. Discovery is the only writer, so the gate still refuses anything
/// no vendor listed.
fn discovered_models() -> &'static Mutex<HashSet<String>> {
    static DISCOVERED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    DISCOVERED.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Widens the gate with models discovery just returned, so a model the vendor
/// added after this release works without shipping a new allow-list.
pub(crate) fn remember_discovered_models(ids: impl IntoIterator<Item = String>) {
    let Ok(mut set) = discovered_models().lock() else {
        return;
    };
    set.extend(ids.into_iter().filter(|id| is_safe_model_id(id)));
}

fn is_discovered(model: &str) -> bool {
    discovered_models()
        .lock()
        .map(|set| set.contains(model))
        .unwrap_or(false)
}

pub(crate) fn cloud_model_allowed(model: &str) -> bool {
    const CLOUD_ALLOW: &[&str] = &[
        "whisper-large-v3",
        "whisper-large-v3-turbo",
        "gpt-transcribe",
        "whisper-1",
        "gpt-4o-transcribe",
        "gpt-4o-mini-transcribe",
        "openai/whisper-large-v3",
        "openai/whisper-1",
        "openai/gpt-4o-transcribe",
    ];
    CLOUD_ALLOW.contains(&model) || is_allowed_model(model) || is_discovered(model)
}

pub(super) fn cloud_transcribe(
    provider: &str,
    model: &str,
    api_key: &str,
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<String> {
    if !cloud_model_allowed(model) {
        anyhow::bail!("Model not in allow-list: {model}");
    }
    match provider {
        "groq" => rig_transcribe(
            groq::new(api_key),
            model,
            provider,
            samples,
            language,
            prompt,
        ),
        "openai" => rig_transcribe(
            openai::OpenAI::new(api_key),
            model,
            provider,
            samples,
            language,
            prompt,
        ),
        "openrouter" => openrouter_transcribe(api_key, model, samples, language, prompt),
        _ => anyhow::bail!("Unknown provider: {provider}"),
    }
}

/// Requests `verbose_json` transcription with segment timestamps from the
/// providers whose endpoint supports it. The returned transcript is built
/// from the segments so text and label timing stay aligned.
pub(super) fn cloud_transcribe_segments(
    provider: &str,
    model: &str,
    api_key: &str,
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<(String, Vec<WhisperSegment>)> {
    if !cloud_model_allowed(model) {
        anyhow::bail!("Model not in allow-list: {model}");
    }
    let url = match provider {
        "groq" => "https://api.groq.com/openai/v1/audio/transcriptions",
        "openai" => "https://api.openai.com/v1/audio/transcriptions",
        _ => anyhow::bail!("Timestamped transcription is not supported for {provider}"),
    };

    let wav_path = write_temp_wav_16k(samples)?;
    let _guard = remove_on_drop(wav_path.clone());
    let wav_bytes = std::fs::read(&wav_path).context("read temp wav for upload")?;
    let file_part = reqwest::blocking::multipart::Part::bytes(wav_bytes)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .context("mime")?;

    let mut form = reqwest::blocking::multipart::Form::new()
        .part("file", file_part)
        .text("model", model.to_string())
        .text("response_format", "verbose_json")
        .text("timestamp_granularities[]", "segment");
    let (language, prompt) = cloud_request_fields(language, prompt);
    if let Some(language) = language {
        form = form.text("language", language.to_string());
    }
    if let Some(prompt) = prompt {
        form = form.text("prompt", prompt.to_string());
    }

    let client = reqwest::blocking::Client::builder()
        .timeout(cloud_timeout(samples.len() as f32 / SAMPLE_RATE))
        .build()
        .context("build reqwest client")?;
    let response = client
        .post(url)
        .bearer_auth(api_key)
        .multipart(form)
        .send()
        .with_context(|| format!("{provider} timestamped transcription request failed"))?;
    let status = response.status();
    let body = response.text().context("read cloud response")?;
    if !status.is_success() {
        anyhow::bail!("{provider} {status}: {body}");
    }
    parse_verbose_segments(&body)
}

#[derive(Debug, serde::Deserialize)]
struct VerboseTranscription {
    #[serde(default)]
    text: String,
    #[serde(default)]
    segments: Vec<VerboseSegment>,
}

#[derive(Debug, serde::Deserialize)]
struct VerboseSegment {
    start: f32,
    end: f32,
    #[serde(default)]
    text: String,
}

fn parse_verbose_segments(body: &str) -> Result<(String, Vec<WhisperSegment>)> {
    let response: VerboseTranscription =
        serde_json::from_str(body).context("parse timestamped transcription response")?;
    let mut transcript = String::new();
    let mut segments = Vec::with_capacity(response.segments.len());
    for segment in response.segments {
        if !segment.start.is_finite()
            || !segment.end.is_finite()
            || segment.start < 0.0
            || segment.end < segment.start
        {
            anyhow::bail!("invalid segment timestamps in transcription response");
        }
        let text = segment.text.trim();
        if text.is_empty() {
            continue;
        }
        if !transcript.is_empty() {
            transcript.push(' ');
        }
        transcript.push_str(text);
        segments.push(WhisperSegment {
            start_secs: segment.start,
            end_secs: segment.end,
            text: text.to_string(),
        });
    }
    if segments.is_empty() {
        transcript = response.text.trim().to_string();
    }
    Ok((transcript, segments))
}

fn rig_transcribe(
    client: openai::OpenAI,
    model: &str,
    provider: &str,
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<String> {
    let (language, prompt) = cloud_request_fields(language, prompt);
    let request = build_request(samples, language, prompt)?;
    let transcriber = client.transcription(model);
    let timeout = cloud_timeout(samples.len() as f32 / SAMPLE_RATE);
    let result =
        block_on(async move { tokio::time::timeout(timeout, transcriber.call(request)).await })?;
    match result {
        Ok(Ok(response)) => Ok(response.text),
        Ok(Err(error)) => Err(provider_error(provider, &error)),
        Err(_elapsed) => anyhow::bail!("{provider} timed out after {}s", timeout.as_secs()),
    }
}

fn build_request(
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<TranscriptionRequest> {
    let wav_path = write_temp_wav_16k(samples)?;
    let _guard = remove_on_drop(wav_path.clone());
    let wav_bytes = std::fs::read(&wav_path).context("read temp wav for upload")?;

    let mut builder = TranscriptionRequestBuilder::new(wav_bytes).filename("audio.wav".to_string());
    if let Some(language) = language {
        builder = builder.language(language.to_string());
    }
    if let Some(prompt) = prompt {
        builder = builder.prompt(prompt.to_string());
    }
    Ok(builder.build())
}

fn cloud_request_fields<'a>(
    language: Option<&'a str>,
    prompt: Option<&'a str>,
) -> (Option<&'a str>, Option<&'a str>) {
    (
        language.map(str::trim).filter(|value| !value.is_empty()),
        prompt.map(str::trim).filter(|value| !value.is_empty()),
    )
}

fn cloud_timeout(clip_secs: f32) -> Duration {
    const MIN_SECS: f32 = 60.0;
    const MAX_SECS: f32 = 900.0;
    const TIMEOUT_SECS_PER_AUDIO_SEC: f32 = 3.0;
    Duration::from_secs_f32((clip_secs * TIMEOUT_SECS_PER_AUDIO_SEC).clamp(MIN_SECS, MAX_SECS))
}

fn openrouter_transcribe(
    api_key: &str,
    model: &str,
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<String> {
    const URL: &str = "https://openrouter.ai/api/v1/audio/transcriptions";

    // Write temp WAV for upload (same 16k mono as local)
    let wav_path = write_temp_wav_16k(samples)?;
    let _guard = remove_on_drop(wav_path.clone());
    let wav_bytes = std::fs::read(&wav_path).context("read temp wav for upload")?;

    let client = reqwest::blocking::Client::builder()
        .timeout(transcribe_timeout(
            samples.len() as f32 / SAMPLE_RATE,
            model,
            GpuProbeMode::Cpu,
        ))
        .build()
        .context("build reqwest client")?;

    let file_part = reqwest::blocking::multipart::Part::bytes(wav_bytes)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .context("mime")?;

    let mut form = reqwest::blocking::multipart::Form::new()
        .part("file", file_part)
        .text("model", model.to_string());
    let (language, prompt) = cloud_request_fields(language, prompt);
    if let Some(language) = language {
        form = form.text("language", language.to_string());
    }
    if let Some(prompt) = prompt {
        form = form.text("prompt", prompt.to_string());
    }
    let resp = client
        .post(URL)
        .bearer_auth(api_key)
        .multipart(form)
        .send()
        .context("cloud transcribe request failed")?;

    let status = resp.status();
    let body = resp.text().context("read cloud response")?;
    if !status.is_success() {
        anyhow::bail!("openrouter {status}: {body}");
    }
    if let Some(text) = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("text")
                .and_then(|text| text.as_str())
                .map(str::to_string)
        })
    {
        return Ok(text);
    }
    Ok(body.trim().trim_matches('"').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every model the Settings UI offers for a cloud provider must be accepted;
    /// a rejection here silently sends the user down the local path instead.
    #[test]
    fn cloud_allow_list_should_accept_every_advertised_cloud_model() {
        for m in [
            "whisper-large-v3",
            "whisper-large-v3-turbo",
            "gpt-transcribe",
            "whisper-1",
            "gpt-4o-transcribe",
            "gpt-4o-mini-transcribe",
            "openai/whisper-large-v3",
            "openai/whisper-1",
            "openai/gpt-4o-transcribe",
        ] {
            assert!(cloud_model_allowed(m), "{m} should be allowed");
        }
    }

    #[test]
    fn cloud_allow_list_should_reject_unknown_models_and_be_exact() {
        // The allow-list is the gate on a metered API, so near-misses must fail.
        for m in [
            "",
            "whisper-2",
            "gpt-4o",
            "Whisper-1",
            "whisper-large-v3 ",
            "evil-model",
        ] {
            assert!(!cloud_model_allowed(m), "{m} must not be allowed");
        }
    }

    #[test]
    fn cloud_allow_list_should_also_accept_local_model_files() {
        // A locally downloaded model is a valid cloud model name too.
        assert!(cloud_model_allowed("ggml-base.en.bin"));
        assert!(!cloud_model_allowed("ggml-not-a-model.bin"));
    }

    #[test]
    fn discovery_should_widen_the_allow_list_for_reported_models_only() {
        // Unique IDs so this test cannot borrow state from another one.
        remember_discovered_models([
            "vendor-new-transcribe".to_string(),
            "bad model; drop table".to_string(),
        ]);

        assert!(cloud_model_allowed("vendor-new-transcribe"));
        assert!(!cloud_model_allowed("bad model; drop table"));
        assert!(!cloud_model_allowed("vendor-unreported-transcribe"));
    }

    /// `cloud_transcribe` must reject an unlisted model before it opens a socket
    /// or spends anything; that ordering is the whole point of the check.
    #[test]
    fn cloud_transcribe_should_reject_an_unlisted_model_without_sending_anything() {
        let err = cloud_transcribe("groq", "evil-model", "key", &[], None, None).unwrap_err();
        assert!(err.to_string().contains("allow-list"), "got: {err}");
    }

    #[test]
    fn cloud_transcribe_should_reject_an_unknown_provider_before_sending_anything() {
        let err = cloud_transcribe("bedrock", "whisper-1", "key", &[], None, None).unwrap_err();
        assert!(err.to_string().contains("bedrock"), "got: {err}");
    }

    #[test]
    fn cloud_request_fields_should_trim_and_drop_empty_values() {
        assert_eq!(cloud_request_fields(Some("  "), Some("")), (None, None));
        assert_eq!(
            cloud_request_fields(Some(" en "), Some(" hi ")),
            (Some("en"), Some("hi"))
        );
    }

    #[test]
    fn cloud_timeout_should_floor_scale_and_cap() {
        assert_eq!(cloud_timeout(5.0), Duration::from_secs(60));
        assert_eq!(cloud_timeout(100.0), Duration::from_secs(300));
        assert_eq!(cloud_timeout(600.0), Duration::from_secs(900));
    }

    #[test]
    fn parse_verbose_segments_should_build_transcript_from_segment_text() {
        let body = r#"{
            "text": "ignored top-level text",
            "segments": [
                {"start": 0.0, "end": 1.25, "text": " Hello "},
                {"start": 1.25, "end": 2.5, "text": "world"}
            ]
        }"#;
        let (transcript, segments) = parse_verbose_segments(body).expect("valid verbose response");

        assert_eq!(transcript, "Hello world");
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].start_secs, 0.0);
        assert_eq!(segments[0].end_secs, 1.25);
        assert_eq!(segments[1].text, "world");
    }

    #[test]
    fn parse_verbose_segments_should_fall_back_to_top_level_text_when_segments_absent() {
        let (transcript, segments) =
            parse_verbose_segments(r#"{"text":"  plain text  "}"#).expect("valid response");

        assert_eq!(transcript, "plain text");
        assert!(segments.is_empty());
    }

    #[test]
    fn parse_verbose_segments_should_skip_empty_segment_text() {
        let body = r#"{
            "segments": [
                {"start": 0.0, "end": 0.5, "text": "   "},
                {"start": 0.5, "end": 1.0, "text": "spoken"}
            ]
        }"#;
        let (transcript, segments) = parse_verbose_segments(body).expect("valid response");

        assert_eq!(segments.len(), 1);
        assert_eq!(transcript, "spoken");
    }

    #[test]
    fn parse_verbose_segments_should_reject_missing_segment_timestamps() {
        let result = parse_verbose_segments(r#"{"segments":[{"text":"hi"}]}"#);

        assert!(result.is_err(), "missing start/end must be malformed");
    }

    #[test]
    fn parse_verbose_segments_should_reject_malformed_json() {
        assert!(parse_verbose_segments("{not json").is_err());
    }

    #[test]
    fn cloud_transcribe_segments_should_reject_an_unlisted_model_before_sending() {
        let err =
            cloud_transcribe_segments("groq", "evil-model", "key", &[], None, None).unwrap_err();

        assert!(err.to_string().contains("allow-list"), "got: {err}");
    }
}
