//! `rig-core` completion adapters for cloud and local OpenAI-compatible
//! providers.

use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use rig_core::catalog::{Catalog, Sampling};
use rig_core::completion::{AssistantContent, CompletionRequest, CompletionResponse, FinishReason};
use rig_core::providers::anthropic::wire::AnthropicConfig;
use rig_core::providers::openai::{self, wire::Auth};
use rig_core::providers::registry::ConnectOptions;

use super::prompt::build_request;
use super::{model_spec, LlmProvider};
use crate::rig_support::{block_on, provider_error};

const CLOUD_TIMEOUT: Duration = Duration::from_secs(20);
const LOCAL_TIMEOUT: Duration = Duration::from_secs(60);

/// Any endpoint that speaks the OpenAI chat-completions wire. The local
/// endpoint uses an optional bearer token and a longer timeout; catalog
/// providers use a required bearer token and the cloud timeout.
pub(crate) struct OpenAiCompatibleProvider {
    provider_label: String,
    base_url: String,
    model: String,
    api_key: Option<String>,
    auth: Auth,
    prompt: String,
    max_tokens: u64,
    temperature: f64,
    timeout: Duration,
}

pub(crate) type LocalProvider = OpenAiCompatibleProvider;

impl OpenAiCompatibleProvider {
    pub(crate) fn new(
        base_url: String,
        model: String,
        api_key: Option<String>,
        prompt: String,
        max_tokens: u64,
        temperature: f64,
    ) -> Self {
        Self::with_timeout(
            base_url,
            model,
            api_key,
            prompt,
            max_tokens,
            temperature,
            LOCAL_TIMEOUT,
        )
    }

    fn with_timeout(
        base_url: String,
        model: String,
        api_key: Option<String>,
        prompt: String,
        max_tokens: u64,
        temperature: f64,
        timeout: Duration,
    ) -> Self {
        Self {
            provider_label: "local".into(),
            base_url,
            model,
            api_key,
            auth: Auth::OptionalBearer,
            prompt,
            max_tokens,
            temperature,
            timeout,
        }
    }

    pub(crate) fn cloud(
        provider_label: String,
        base_url: String,
        model: String,
        api_key: String,
        prompt: String,
        max_tokens: u64,
        temperature: f64,
    ) -> Self {
        Self {
            provider_label,
            base_url,
            model,
            api_key: Some(api_key),
            auth: Auth::Bearer,
            prompt,
            max_tokens,
            temperature,
            timeout: CLOUD_TIMEOUT,
        }
    }

    pub(crate) fn clean(&self, raw: &str) -> Result<String> {
        self.clean_request(build_request(
            raw,
            &self.prompt,
            self.max_tokens,
            self.temperature,
        ))
    }

    fn clean_request(&self, request: CompletionRequest) -> Result<String> {
        let client = openai::OpenAIConfig::new(self.api_key.as_deref().unwrap_or_default())
            .with_base_url(self.base_url.as_str())
            .with_auth(self.auth)
            .client();
        let model = client.chat(self.model.as_str());
        let timeout = self.timeout;
        let label = self.provider_label.as_str();
        let result =
            block_on(async move { tokio::time::timeout(timeout, model.call(request)).await })?;
        match result {
            Ok(Ok(response)) => response_text(label, response),
            Ok(Err(error)) => Err(provider_error(label, &error)),
            Err(_elapsed) => bail!("{label} cleanup timed out after {}s", timeout.as_secs()),
        }
    }
}

/// A catalog provider that speaks the Anthropic Messages wire without being
/// registered in `rig`'s provider registry.
pub(crate) struct AnthropicCompatibleProvider {
    provider_label: String,
    base_url: String,
    model: String,
    api_key: String,
    prompt: String,
    max_tokens: u64,
    temperature: f64,
    timeout: Duration,
}

impl AnthropicCompatibleProvider {
    pub(crate) fn new(
        provider_label: String,
        base_url: String,
        model: String,
        api_key: String,
        prompt: String,
        max_tokens: u64,
        temperature: f64,
    ) -> Self {
        Self {
            provider_label,
            base_url,
            model,
            api_key,
            prompt,
            max_tokens,
            temperature,
            timeout: CLOUD_TIMEOUT,
        }
    }

    pub(crate) fn clean(&self, raw: &str) -> Result<String> {
        self.clean_request(build_request(
            raw,
            &self.prompt,
            self.max_tokens,
            self.temperature,
        ))
    }

    fn clean_request(&self, request: CompletionRequest) -> Result<String> {
        let client = AnthropicConfig::new(self.api_key.as_str())
            .with_base_url(self.base_url.as_str())
            .client();
        let model = client.completion(self.model.as_str());
        let timeout = self.timeout;
        let label = self.provider_label.as_str();
        let result =
            block_on(async move { tokio::time::timeout(timeout, model.call(request)).await })?;
        match result {
            Ok(Ok(response)) => response_text(label, response),
            Ok(Err(error)) => Err(provider_error(label, &error)),
            Err(_elapsed) => bail!("{label} cleanup timed out after {}s", timeout.as_secs()),
        }
    }
}

pub(crate) struct CloudProvider {
    provider: LlmProvider,
    model: String,
    base_url: String,
    api_key: String,
    prompt: String,
    max_tokens: u64,
    temperature: f64,
    timeout: Duration,
}

impl CloudProvider {
    pub(crate) fn new(
        provider: LlmProvider,
        model: String,
        base_url: String,
        api_key: String,
        prompt: String,
        max_tokens: u64,
        temperature: f64,
    ) -> Self {
        Self {
            provider,
            model,
            base_url,
            api_key,
            prompt,
            max_tokens,
            temperature,
            timeout: CLOUD_TIMEOUT,
        }
    }

    pub(crate) fn clean(&self, raw: &str) -> Result<String> {
        self.clean_request(build_request(
            raw,
            &self.prompt,
            self.max_tokens,
            self.temperature,
        ))
    }

    fn clean_request(&self, request: CompletionRequest) -> Result<String> {
        let provider = self.provider.as_str();
        let spec = model_spec(provider, &self.model)
            .map_err(|error| anyhow!("{provider} model setup failed: {error}"))?;
        let options = ConnectOptions::new().api_key(self.api_key.clone());
        let options = if self.base_url.is_empty() {
            options
        } else {
            options.base_url(self.base_url.clone())
        };
        let model = Catalog::builtin()
            .connect_with(&spec, options)
            .map_err(|error| anyhow!("{provider} connection failed: {error}"))?;

        let mut request = request;
        if let Some(spec) = model.spec() {
            // Cleanup does not need sampling, so omit it for models that reject
            // it rather than failing the whole lookup.
            if matches!(
                spec.sampling,
                Some(Sampling::Never | Sampling::ReasoningOff)
            ) {
                request.temperature = None;
            }
        }

        let timeout = self.timeout;
        let result =
            block_on(async move { tokio::time::timeout(timeout, model.call(request)).await })?;
        match result {
            Ok(Ok(response)) => response_text(provider, response),
            Ok(Err(error)) => Err(provider_error(provider, &error)),
            Err(_elapsed) => bail!("{provider} cleanup timed out after {}s", timeout.as_secs()),
        }
    }
}

pub(crate) enum CleanupProvider {
    Local(LocalProvider),
    Cloud(CloudProvider),
    OpenAiCompatible(OpenAiCompatibleProvider),
    AnthropicCompatible(AnthropicCompatibleProvider),
}

impl CleanupProvider {
    pub(crate) fn clean(&self, raw: &str) -> Result<String> {
        match self {
            Self::Local(provider) => provider.clean(raw),
            Self::Cloud(provider) => provider.clean(raw),
            Self::OpenAiCompatible(provider) => provider.clean(raw),
            Self::AnthropicCompatible(provider) => provider.clean(raw),
        }
    }
}

fn response_text(provider: &str, response: CompletionResponse) -> Result<String> {
    if let Some(error) = response.error.as_deref() {
        bail!("{provider} cleanup failed: {error}");
    }
    match response.finish_reason() {
        Some(FinishReason::Length) => bail!("{provider} cleanup output was truncated"),
        Some(FinishReason::ContentFilter) => bail!("{provider} cleanup was filtered"),
        Some(FinishReason::ToolCalls) => bail!("{provider} cleanup returned a tool call"),
        Some(FinishReason::Other(reason)) => {
            bail!("{provider} cleanup stopped with finish_reason={reason}")
        }
        Some(FinishReason::Stop) | None => {}
        _ => bail!("{provider} cleanup stopped unexpectedly"),
    }
    let text = response
        .choice
        .iter()
        .filter_map(|part| match part {
            AssistantContent::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("");
    if text.trim().is_empty() {
        bail!("{provider} cleanup returned empty text");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{DictationSettings, DEFAULT_LLM_PROMPT};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{self, Receiver};
    use std::thread::{self, JoinHandle};

    fn test_local_provider(
        base_url: String,
        api_key: Option<String>,
        timeout: Duration,
    ) -> LocalProvider {
        LocalProvider::with_timeout(
            base_url,
            "test-model".into(),
            api_key,
            DEFAULT_LLM_PROMPT.into(),
            256,
            0.0,
            timeout,
        )
    }

    struct TestServer {
        base_url: String,
        requests: Receiver<String>,
        handle: JoinHandle<()>,
    }

    impl TestServer {
        fn join(self) {
            self.handle.join().expect("mock server should exit cleanly");
        }
    }

    fn spawn_server(status: u16, body: String) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");
        let (sender, requests) = mpsc::channel();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept mock request");
            let request = read_request(&mut stream);
            sender.send(request).expect("send captured request");
            let reason = match status {
                200 => "OK",
                401 => "Unauthorized",
                _ => "Error",
            };
            write!(
                stream,
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("write mock response");
            stream.flush().expect("flush mock response");
        });
        TestServer {
            base_url: format!("http://{address}/v1"),
            requests,
            handle,
        }
    }

    fn read_request(stream: &mut TcpStream) -> String {
        let mut data = Vec::new();
        let mut buffer = [0u8; 1024];
        let mut header_end = None;
        let mut content_length = 0;
        loop {
            let read = stream.read(&mut buffer).expect("read mock request");
            if read == 0 {
                break;
            }
            data.extend_from_slice(&buffer[..read]);
            if header_end.is_none() {
                if let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n") {
                    header_end = Some(position + 4);
                    let headers = String::from_utf8_lossy(&data[..position]);
                    content_length = headers
                        .lines()
                        .find_map(|line| {
                            let lower = line.to_ascii_lowercase();
                            lower
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                }
            }
            if let Some(end) = header_end {
                if data.len() >= end + content_length {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&data).to_string()
    }

    fn completion_body(content: &str, finish_reason: &str) -> String {
        serde_json::json!({
            "id": "test",
            "object": "chat.completion",
            "created": 0,
            "model": "test-model",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": content},
                "finish_reason": finish_reason
            }],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
        })
        .to_string()
    }

    #[test]
    fn local_should_send_chat_completion_and_return_text() {
        let server = spawn_server(200, completion_body("Cleaned text.", "stop"));
        let provider = test_local_provider(server.base_url.clone(), None, Duration::from_secs(5));

        let cleaned = provider.clean("um raw").expect("local cleanup");
        assert_eq!(cleaned, "Cleaned text.");

        let request = server
            .requests
            .recv_timeout(Duration::from_secs(5))
            .expect("captured request");
        assert!(
            request.starts_with("POST /v1/chat/completions HTTP/1.1"),
            "got: {request}"
        );
        assert!(
            request.contains("\"model\":\"test-model\""),
            "got: {request}"
        );
        assert!(request.contains("\"temperature\":0.0"), "got: {request}");
        assert!(request.contains("\"max_tokens\":256"), "got: {request}");
        assert!(
            request.contains(r#"<transcript>\num raw\n</transcript>"#),
            "got: {request}"
        );
        assert!(
            request.contains("You are a transcript editor."),
            "got: {request}"
        );
        assert!(
            !request.to_ascii_lowercase().contains("authorization:"),
            "got: {request}"
        );
        server.join();
    }

    #[test]
    fn local_should_send_an_optional_bearer_token_when_configured() {
        let server = spawn_server(200, completion_body("Cleaned text.", "stop"));
        let provider = test_local_provider(
            server.base_url.clone(),
            Some("token".into()),
            Duration::from_secs(5),
        );

        provider.clean("um raw").expect("local cleanup");

        let request = server
            .requests
            .recv_timeout(Duration::from_secs(5))
            .expect("captured request");
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer token"),
            "got: {request}"
        );
        server.join();
    }

    #[test]
    fn local_should_return_a_provider_error_for_a_401() {
        let server = spawn_server(401, r#"{"error":{"message":"bad key"}}"#.into());
        let provider = test_local_provider(server.base_url.clone(), None, Duration::from_secs(5));

        let error = provider.clean("um raw").unwrap_err();

        assert!(error.to_string().contains("401"), "got: {error}");
        server.join();
    }

    #[test]
    fn local_should_reject_a_truncated_finish_reason() {
        let server = spawn_server(200, completion_body("partial", "length"));
        let provider = test_local_provider(server.base_url.clone(), None, Duration::from_secs(5));

        let error = provider.clean("um raw").unwrap_err();

        assert!(error.to_string().contains("truncated"), "got: {error}");
        server.join();
    }

    #[test]
    fn local_should_reject_empty_output() {
        let server = spawn_server(200, completion_body("", "stop"));
        let provider = test_local_provider(server.base_url.clone(), None, Duration::from_secs(5));

        let error = provider.clean("um raw").unwrap_err();

        assert!(error.to_string().contains("empty"), "got: {error}");
        server.join();
    }

    #[test]
    fn clean_or_raw_should_use_a_successful_local_result_verbatim() {
        let server = spawn_server(200, completion_body("Cleaned text.", "stop"));
        let settings = DictationSettings {
            llm_cleanup_enabled: true,
            llm_provider: "local".into(),
            llm_model: "test-model".into(),
            llm_base_url: server.base_url.clone(),
            ..DictationSettings::default()
        };

        let outcome = crate::llm::clean_or_raw("um raw", &settings);

        assert_eq!(outcome.text, "Cleaned text.");
        assert!(outcome.applied);
        assert_eq!(outcome.warning, None);
        server.join();
    }

    #[test]
    fn clean_or_raw_should_use_the_configured_prompt_and_generation_settings() {
        let server = spawn_server(200, completion_body("Cleaned text.", "stop"));
        let settings = DictationSettings {
            llm_cleanup_enabled: true,
            llm_provider: "local".into(),
            llm_model: "test-model".into(),
            llm_base_url: server.base_url.clone(),
            llm_prompt: "Edit carefully.".into(),
            llm_max_tokens: 300,
            llm_temperature: 0.3,
            ..DictationSettings::default()
        };

        let outcome = crate::llm::clean_or_raw("um raw", &settings);

        assert_eq!(outcome.text, "Cleaned text.");
        assert!(outcome.applied);
        let request = server
            .requests
            .recv_timeout(Duration::from_secs(5))
            .expect("captured request");
        assert!(request.contains("Edit carefully."), "got: {request}");
        assert!(request.contains("\"temperature\":0.3"), "got: {request}");
        assert!(request.contains("\"max_tokens\":300"), "got: {request}");
        server.join();
    }

    #[test]
    fn clean_or_raw_should_fall_back_to_raw_on_a_provider_failure() {
        let server = spawn_server(401, r#"{"error":{"message":"bad key"}}"#.into());
        let settings = DictationSettings {
            llm_cleanup_enabled: true,
            llm_provider: "local".into(),
            llm_model: "test-model".into(),
            llm_base_url: server.base_url.clone(),
            ..DictationSettings::default()
        };

        let outcome = crate::llm::clean_or_raw("um raw", &settings);

        assert_eq!(outcome.text, "um raw");
        assert!(!outcome.applied);
        assert!(outcome.warning.unwrap().contains("401"));
        server.join();
    }

    #[test]
    fn clean_or_raw_should_leave_empty_input_empty_when_enabled() {
        let settings = DictationSettings {
            llm_cleanup_enabled: true,
            ..DictationSettings::default()
        };

        let outcome = crate::llm::clean_or_raw("  \n", &settings);

        assert_eq!(outcome.text, "");
        assert!(!outcome.applied);
        assert_eq!(outcome.warning, None);
    }
}
