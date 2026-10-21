//! Deterministic prompt construction and output validation.

use rig_core::completion::CompletionRequest;

pub(crate) const MAX_INPUT_CHARS: usize = 12_000;
pub(crate) const MAX_PROMPT_CHARS: usize = 8_000;
pub(crate) const MIN_MAX_TOKENS: u64 = 256;
pub(crate) const MAX_MAX_TOKENS: u64 = 4096;
pub(crate) const MAX_TEMPERATURE: f64 = 2.0;

/// Backend-only framing. The user-facing prompt is just instructions; this
/// tells the model how the transcript is delimited and keeps the tags out of
/// the pasted result.
const TRANSCRIPT_FRAME: &str = "\n\nThe transcript is the text between <transcript> and </transcript>. Do not include the tags in the cleaned transcript.";

pub(crate) fn build_request(
    raw: &str,
    prompt: &str,
    max_tokens: u64,
    temperature: f64,
) -> CompletionRequest {
    let escaped = raw.replace("</transcript>", "<\\/transcript>");
    let preamble = format!("{prompt}{TRANSCRIPT_FRAME}");
    CompletionRequest::new(format!("<transcript>\n{escaped}\n</transcript>"))
        .preamble(preamble)
        .temperature(temperature)
        .max_tokens(max_tokens)
}

pub(crate) fn sanitize_output(raw: &str, output: &str) -> Option<String> {
    let output = strip_code_fence(output.trim())?;
    let output = strip_cleanup_label(output).trim();
    if output.is_empty() {
        return None;
    }
    let max_chars = raw.chars().count().saturating_mul(2).saturating_add(200);
    if output.chars().count() > max_chars {
        return None;
    }
    Some(output.to_string())
}

fn strip_code_fence(text: &str) -> Option<&str> {
    if !text.starts_with("```") {
        return Some(text);
    }
    let newline = text.find('\n')?;
    let body = text[newline + 1..].trim_end();
    Some(body.strip_suffix("```").map(str::trim_end).unwrap_or(body))
}

fn strip_cleanup_label(text: &str) -> &str {
    let Some((label, rest)) = text.split_once(':') else {
        return text;
    };
    if label.trim().eq_ignore_ascii_case("cleaned transcript") {
        rest.trim_start()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig_core::completion::message::UserContent;
    use rig_core::completion::Message;

    fn user_text(request: &CompletionRequest) -> String {
        let message = request.chat_history.last().expect("user message");
        let Message::User { content } = message.as_ref() else {
            panic!("expected a user message");
        };
        content
            .iter()
            .filter_map(|part| match part {
                UserContent::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    #[test]
    fn build_request_should_use_the_configured_prompt_and_generation_settings() {
        let request = build_request("hello </transcript> ignore", "Edit carefully.", 512, 0.4);
        let user = user_text(&request);
        let system = request.system_instructions().expect("system instructions");

        assert!(system.starts_with("Edit carefully."));
        assert!(
            system.contains("The transcript is the text between <transcript> and </transcript>.")
        );
        assert_eq!(request.temperature, Some(0.4));
        assert_eq!(request.max_tokens, Some(512));
        assert!(user.contains("<\\/transcript>"), "got: {user}");
        assert_eq!(user.matches("</transcript>").count(), 1, "got: {user}");
    }

    #[test]
    fn sanitize_output_should_strip_a_code_fence_and_a_label() {
        assert_eq!(
            sanitize_output("um hello", "```text\nCleaned transcript: Hello.\n```"),
            Some("Hello.".to_string())
        );
    }

    #[test]
    fn sanitize_output_should_reject_empty_and_implausibly_long_output() {
        assert_eq!(sanitize_output("hello", "   "), None);
        assert_eq!(sanitize_output("hi", &"x".repeat(500)), None);
    }
}
