//! One interface over four backends: local whisper-cli, plus Groq, OpenAI and
//! OpenRouter.
//!
//! Local is the only provider that honours the GPU probe and the memory gate.
//! The cloud ones have neither: Groq and OpenAI go through `rig-core` for
//! plain text and their verbose-JSON endpoints for timestamped segments, while
//! OpenRouter keeps its text-only multipart request path.

use anyhow::{Context, Result};

use super::cloud::{cloud_transcribe, cloud_transcribe_segments};
use super::process::probed_gpu_mode;
use super::process::transcribe_via_cli;
use super::WhisperSegment;
use crate::audio::contains_speech;
use crate::provider_keys::get_provider_key;
use crate::settings::GpuProbeMode;

/// User-facing reason speaker labels cannot be produced for the active model.
pub(crate) const SEGMENTS_REQUIRED_ERROR: &str = "Speaker labels require timestamped transcription — switch to a local Whisper model or a cloud model that returns segments.";

/// Source of truth for which provider/model pairs return segment timestamps.
/// OpenRouter stays text-only until its multipart response path is verified.
pub(crate) fn supports_segment_timestamps(provider: &str, model: &str) -> bool {
    match provider {
        "local" => true,
        "groq" => matches!(model, "whisper-large-v3" | "whisper-large-v3-turbo"),
        "openai" => model == "whisper-1",
        _ => false,
    }
}

pub(crate) trait WhisperProvider: Send + Sync {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String>;

    /// Timestamped segments alongside the transcript when the backend can
    /// provide them. Default is None for text-only backends; local CLI output
    /// carries `[START --> END]` lines and supported cloud endpoints return
    /// verbose-JSON segments.
    fn transcribe_segments(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<Option<(String, Vec<WhisperSegment>)>> {
        let _ = (samples, language, prompt);
        Ok(None)
    }
}

/// Transcribes `samples` only when they contain speech.
pub(crate) fn transcribe_if_speech(
    provider: &dyn WhisperProvider,
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<String> {
    if !contains_speech(samples) {
        return Ok(String::new());
    }
    provider.transcribe(samples, language, prompt)
}

/// Returns empty segments for silence so callers do not fall back to text-only transcription.
pub(crate) fn transcribe_segments_if_speech(
    provider: &dyn WhisperProvider,
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<Option<(String, Vec<WhisperSegment>)>> {
    if !contains_speech(samples) {
        return Ok(Some((String::new(), Vec::new())));
    }
    provider.transcribe_segments(samples, language, prompt)
}

pub(crate) struct LocalProvider {
    pub model_file: String,
    pub use_gpu: bool,
    /// GPU compute path to request. Ignored when `use_gpu` is false, since the
    /// CPU path never sets `VK_DISABLE_F16`.
    pub gpu_mode: GpuProbeMode,
}

impl WhisperProvider for LocalProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        Ok(transcribe_via_cli(
            samples,
            &self.model_file,
            language,
            prompt,
            self.use_gpu,
            self.gpu_mode,
        )?
        .0)
    }

    fn transcribe_segments(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<Option<(String, Vec<WhisperSegment>)>> {
        Ok(Some(transcribe_via_cli(
            samples,
            &self.model_file,
            language,
            prompt,
            self.use_gpu,
            self.gpu_mode,
        )?))
    }
}

/// Cloud STT adapter. Groq, OpenAI and OpenRouter share the same shape, so
/// the vendor id is carried as data instead of three copies.
struct CloudProvider {
    vendor: String,
    model: String,
    api_key: String,
}

impl WhisperProvider for CloudProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        cloud_transcribe(
            &self.vendor,
            &self.model,
            &self.api_key,
            samples,
            language,
            prompt,
        )
    }

    fn transcribe_segments(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<Option<(String, Vec<WhisperSegment>)>> {
        if !supports_segment_timestamps(&self.vendor, &self.model) {
            return Ok(None);
        }
        match cloud_transcribe_segments(
            &self.vendor,
            &self.model,
            &self.api_key,
            samples,
            language,
            prompt,
        ) {
            Ok(result) => Ok(Some(result)),
            Err(error) => {
                // Labels are enrichment; keep the transcript by falling back
                // to the existing text-only transport.
                eprintln!(
                    "whisper: segment transcription failed for {}/{}: {error:#}; falling back to text-only",
                    self.vendor, self.model
                );
                let transcript = self.transcribe(samples, language, prompt)?;
                Ok(Some((transcript, Vec::new())))
            }
        }
    }
}

/// Builds the cloud adapter for one of the supported cloud provider ids.
pub(crate) fn cloud_provider_for(
    provider: &str,
    model: String,
    api_key: String,
) -> Result<Box<dyn WhisperProvider>> {
    match provider {
        "groq" | "openai" | "openrouter" => Ok(Box::new(CloudProvider {
            vendor: provider.to_string(),
            model,
            api_key,
        })),
        _ => anyhow::bail!("Unknown whisper provider: {provider}"),
    }
}

pub(crate) fn provider_for(
    provider: &str,
    model_file: &str,
    use_gpu: bool,
) -> Result<Box<dyn WhisperProvider>> {
    match provider {
        "local" => Ok(Box::new(LocalProvider {
            model_file: model_file.to_string(),
            use_gpu,
            gpu_mode: probed_gpu_mode(),
        })),
        "groq" | "openai" | "openrouter" => {
            let key = get_provider_key(provider)
                .map_err(anyhow::Error::msg)?
                .with_context(|| format!("No API key for {provider} - set it in Settings"))?;
            cloud_provider_for(provider, model_file.to_string(), key)
        }
        _ => anyhow::bail!("Unknown whisper provider: {provider}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingProvider {
        transcribe_calls: AtomicUsize,
        segment_calls: AtomicUsize,
    }

    impl CountingProvider {
        fn new() -> Self {
            Self {
                transcribe_calls: AtomicUsize::new(0),
                segment_calls: AtomicUsize::new(0),
            }
        }
    }

    impl WhisperProvider for CountingProvider {
        fn transcribe(
            &self,
            _samples: &[f32],
            _language: Option<&str>,
            _prompt: Option<&str>,
        ) -> Result<String> {
            self.transcribe_calls.fetch_add(1, Ordering::Relaxed);
            Ok("transcript".into())
        }

        fn transcribe_segments(
            &self,
            _samples: &[f32],
            _language: Option<&str>,
            _prompt: Option<&str>,
        ) -> Result<Option<(String, Vec<WhisperSegment>)>> {
            self.segment_calls.fetch_add(1, Ordering::Relaxed);
            Ok(Some(("transcript".into(), Vec::new())))
        }
    }

    const SILENT_SAMPLES: [f32; 1_600] = [0.0; 1_600];
    const AUDIBLE_SAMPLES: [f32; 1_600] = [0.1; 1_600];

    #[test]
    fn transcribe_if_speech_should_skip_silent_audio() {
        let provider = CountingProvider::new();
        let transcript = transcribe_if_speech(&provider, &SILENT_SAMPLES, None, None).unwrap();
        assert!(
            transcript.is_empty(),
            "silent audio should yield an empty transcript"
        );
        assert_eq!(
            provider.transcribe_calls.load(Ordering::Relaxed),
            0,
            "silent audio must not dispatch to the provider"
        );
    }

    #[test]
    fn transcribe_if_speech_should_call_provider_for_audible_audio() {
        let provider = CountingProvider::new();
        let transcript = transcribe_if_speech(&provider, &AUDIBLE_SAMPLES, None, None).unwrap();
        assert_eq!(transcript, "transcript");
        assert_eq!(provider.transcribe_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn transcribe_segments_if_speech_should_skip_silent_audio() {
        let provider = CountingProvider::new();
        let result = transcribe_segments_if_speech(&provider, &SILENT_SAMPLES, None, None)
            .unwrap()
            .expect("silence should return an empty segment result, not None");
        assert!(
            result.0.is_empty() && result.1.is_empty(),
            "silent audio should yield an empty text and segment list"
        );
        assert_eq!(
            provider.segment_calls.load(Ordering::Relaxed),
            0,
            "silent audio must not dispatch to the provider"
        );
        assert_eq!(provider.transcribe_calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn transcribe_segments_if_speech_should_delegate_for_audible_audio() {
        let provider = CountingProvider::new();
        let result = transcribe_segments_if_speech(&provider, &AUDIBLE_SAMPLES, None, None)
            .unwrap()
            .expect("audible audio should delegate to the provider");
        assert_eq!(result.0, "transcript");
        assert_eq!(provider.segment_calls.load(Ordering::Relaxed), 1);
        assert_eq!(provider.transcribe_calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn supports_segment_timestamps_should_match_the_approved_capability_matrix() {
        assert!(supports_segment_timestamps("local", "ggml-base.bin"));
        assert!(supports_segment_timestamps("groq", "whisper-large-v3"));
        assert!(supports_segment_timestamps(
            "groq",
            "whisper-large-v3-turbo"
        ));
        assert!(supports_segment_timestamps("openai", "whisper-1"));
        assert!(!supports_segment_timestamps(
            "groq",
            "distil-whisper-large-v3-en"
        ));
        assert!(!supports_segment_timestamps("openai", "gpt-transcribe"));
        assert!(!supports_segment_timestamps("openai", "gpt-4o-transcribe"));
        assert!(!supports_segment_timestamps(
            "openrouter",
            "openai/whisper-large-v3"
        ));
        assert!(!supports_segment_timestamps(
            "openrouter",
            "openai/whisper-1"
        ));
        assert!(!supports_segment_timestamps("bedrock", "whisper-1"));
    }

    #[test]
    fn provider_for_should_reject_an_unknown_provider_and_name_it() {
        // `Box<dyn WhisperProvider>` is not Debug, so unwrap_err is unavailable.
        let err = provider_for("bedrock", "ggml-base.en.bin", true)
            .err()
            .expect("an unknown provider must be rejected");
        assert!(
            err.to_string().contains("bedrock"),
            "the error should name the provider, got: {err}"
        );
    }

    #[test]
    fn provider_for_should_build_local_without_reading_the_keyring() {
        // The local path must never depend on a stored API key.
        assert!(provider_for("local", "ggml-base.en.bin", true).is_ok());
        assert!(provider_for("local", "ggml-base.en.bin", false).is_ok());
    }
}
