//! One interface over four backends: local whisper-cli, plus Groq, OpenAI and
//! OpenRouter.
//!
//! Local is the only provider that honours the GPU probe and the memory gate.
//! The cloud ones are thin text-only adapters with neither: Groq and OpenAI go
//! through `rig-core`, and OpenRouter keeps its multipart request path.

use anyhow::{Context, Result};

use super::cloud::cloud_transcribe;
use super::process::probed_gpu_mode;
use super::process::transcribe_via_cli;
use super::WhisperSegment;
use crate::provider_keys::get_provider_key;
use crate::settings::GpuProbeMode;

pub(crate) trait WhisperProvider: Send + Sync {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String>;

    /// Timestamped segments alongside the transcript when the backend can
    /// provide them. Default is None (cloud providers return text only);
    /// local CLI output carries `[START --> END]` lines.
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

/// Text-only cloud STT adapter. Groq, OpenAI and OpenRouter share the same
/// shape, so the vendor id is carried as data instead of three copies.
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
