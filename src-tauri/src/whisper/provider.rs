//! One interface over four backends: local whisper-cli, plus Groq, OpenAI and
//! OpenRouter.
//!
//! Local is the only provider that honours the GPU probe and the memory gate;
//! the cloud ones post plain JSON and have neither.

use anyhow::{Context, Result};

use super::catalog::{get_api_key, is_allowed_model};
use super::output::write_temp_wav_16k;
use super::process::probed_gpu_mode;
use super::process::{transcribe_timeout, transcribe_via_cli};
use super::WhisperSegment;
use crate::settings::GpuProbeMode;

pub(crate) trait WhisperProvider: Send + Sync {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String>;

    /// Timestamped segments alongside the transcript when the backend can
    /// provide them. Default is None (cloud providers post plain-JSON
    /// transcriptions); local CLI output carries `[START --> END]` lines.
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

pub(crate) fn cloud_model_allowed(model: &str) -> bool {
    const CLOUD_ALLOW: &[&str] = &[
        "whisper-large-v3",
        "whisper-large-v3-turbo",
        "distil-whisper-large-v3-en",
        "whisper-1",
        "gpt-4o-transcribe",
        "gpt-4o-mini-transcribe",
        "openai/whisper-large-v3",
        "openai/whisper-1",
        "openai/gpt-4o-transcribe",
    ];
    CLOUD_ALLOW.contains(&model) || is_allowed_model(model)
}

pub(crate) struct GroqProvider {
    pub model: String,
    pub api_key: String,
}
pub(crate) struct OpenAIProvider {
    pub model: String,
    pub api_key: String,
}
pub(crate) struct OpenRouterProvider {
    pub model: String,
    pub api_key: String,
}

fn cloud_transcribe(
    provider: &str,
    model: &str,
    api_key: &str,
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<String> {
    if !cloud_model_allowed(model) && !is_allowed_model(model) {
        anyhow::bail!("Model not in allow-list: {model}");
    }
    let url = match provider {
        "groq" => "https://api.groq.com/openai/v1/audio/transcriptions",
        "openai" => "https://api.openai.com/v1/audio/transcriptions",
        "openrouter" => "https://openrouter.ai/api/v1/audio/transcriptions",
        _ => anyhow::bail!("Unknown provider: {provider}"),
    };
    if !(url.starts_with("https://api.groq.com/")
        || url.starts_with("https://api.openai.com/")
        || url.starts_with("https://openrouter.ai/"))
    {
        anyhow::bail!("Invalid provider URL");
    }

    // Write temp WAV for upload (same 16k mono as local)
    let wav_path = write_temp_wav_16k(samples)?;
    let _guard = scopeguard::guard(wav_path.clone(), |p| {
        let _ = std::fs::remove_file(&p);
    });
    let wav_bytes = std::fs::read(&wav_path).context("read temp wav for upload")?;

    let client = reqwest::blocking::Client::builder()
        .timeout(transcribe_timeout(
            samples.len() as f32 / 16000.0,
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
    if let Some(lang) = language {
        if !lang.trim().is_empty() {
            form = form.text("language", lang.to_string());
        }
    }
    if let Some(p) = prompt {
        let t = p.trim();
        if !t.is_empty() {
            form = form.text("prompt", t.to_string());
        }
    }
    let resp = client
        .post(url)
        .bearer_auth(api_key)
        .multipart(form)
        .send()
        .context("cloud transcribe request failed")?;

    let status = resp.status();
    let body = resp.text().context("read cloud response")?;
    if !status.is_success() {
        anyhow::bail!("{provider} {status}: {body}");
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
        if let Some(t) = v.get("text").and_then(|x| x.as_str()) {
            return Ok(t.to_string());
        }
    }
    Ok(body.trim().trim_matches('"').to_string())
}

impl WhisperProvider for GroqProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        cloud_transcribe(
            "groq",
            &self.model,
            &self.api_key,
            samples,
            language,
            prompt,
        )
    }
}
impl WhisperProvider for OpenAIProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        cloud_transcribe(
            "openai",
            &self.model,
            &self.api_key,
            samples,
            language,
            prompt,
        )
    }
}
impl WhisperProvider for OpenRouterProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        cloud_transcribe(
            "openrouter",
            &self.model,
            &self.api_key,
            samples,
            language,
            prompt,
        )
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
        "groq" => {
            let key = get_api_key("groq").context("No API key for groq — set it in Settings")?;
            Ok(Box::new(GroqProvider {
                model: model_file.to_string(),
                api_key: key,
            }))
        }
        "openai" => {
            let key =
                get_api_key("openai").context("No API key for openai — set it in Settings")?;
            Ok(Box::new(OpenAIProvider {
                model: model_file.to_string(),
                api_key: key,
            }))
        }
        "openrouter" => {
            let key = get_api_key("openrouter")
                .context("No API key for openrouter — set it in Settings")?;
            Ok(Box::new(OpenRouterProvider {
                model: model_file.to_string(),
                api_key: key,
            }))
        }
        _ => anyhow::bail!("Unknown whisper provider: {provider}"),
    }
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
            "distil-whisper-large-v3-en",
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
}
