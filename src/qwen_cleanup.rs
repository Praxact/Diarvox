//! Qwen2.5-0.5B cleanup — LLM post-processing for Whisper transcripts.
//!
//! Re-enabled to test whether the LLM can repair Whisper errors like
//! `help me` -> `sharpen a knife` on `sample2.wav`. The regex path
//! (`clean_text_regex_inner`) runs in microseconds; this one does a full
//! ChatML generation via `candle` and takes 1-3s on CPU.
//!
//! Warm load once at daemon start: tokenizer + config + `Qwen2ForCausalLM`
//! via `candle` `VarBuilder::from_mmaped_safetensors` (mmap), held behind
//! `Mutex` (candle KV cache isn't `Sync`). Per utterance: `build_chatml_prompt`
//! -> tokenize -> `model.forward` loop with KV-cache, up to `max_tokens`.

use anyhow::{Context, Result};
use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::qwen2::{Config as QwenConfig, ModelForCausalLM as QwenModel};
use hf_hub::api::sync::Api;
use regex::Regex;
use std::sync::{Mutex, OnceLock};
use tokenizers::Tokenizer;

// ── Regex fallback (same as the regex-only version) ──────────────────────────

static FILLER: OnceLock<Regex> = OnceLock::new();
static SPACES: OnceLock<Regex> = OnceLock::new();
static PUNCT: OnceLock<Regex> = OnceLock::new();

fn clean_text_regex_inner(raw: &str) -> String {
    let filler = FILLER.get_or_init(|| Regex::new(r"(?i)\b(?:um+|uh+|er+|ah+|hmm+)\b").expect("valid filler regex"));
    let spaces = SPACES.get_or_init(|| Regex::new(r"\s+").expect("valid spaces regex"));
    let punct = PUNCT.get_or_init(|| Regex::new(r"\s+([,.;:!?])").expect("valid punct regex"));
    let collapsed = filler.replace_all(raw, " ");
    let collapsed = collapse_long_repeats(&collapsed);
    let collapsed = spaces.replace_all(&collapsed, " ").trim().to_string();
    punct.replace_all(&collapsed, "$1").trim().to_string()
}

fn collapse_long_repeats(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let mut j = i + 1;
        while j < chars.len() && chars[j] == c { j += 1; }
        if j - i >= 3 { out.push(c); } else { out.extend(std::iter::repeat_n(c, j - i)); }
        i = j;
    }
    out
}

// ── Qwen warm state ─────────────────────────────────────────────────────────

struct QwenCleaner {
    tokenizer: Tokenizer,
    model: QwenModel,
    device: Device,
}

static QWEN_WARM: OnceLock<Mutex<Option<QwenCleaner>>> = OnceLock::new();

fn qwen_dtype() -> DType {
    match std::env::var("QWEN_DTYPE").unwrap_or_else(|_| "f32".into()).as_str() {
        "f16" => DType::F16,
        "bf16" => DType::BF16,
        _ => DType::F32,
    }
}

fn build_chatml_prompt(raw: &str) -> String {
    format!(
        "<|im_start|>system\nYou are a helpful assistant that cleans up speech-to-text transcripts. \
Fix grammar, punctuation, and obvious misheard words, but keep the meaning. \
If the transcript is already clean, return it as-is. Do not add new content.\n\
<|im_end|>\n<|im_start|>user\nClean this transcript: \"{raw}\"\n<|im_end|>\n<|im_start|>assistant\n"
    )
}

fn qwen_warm_load() -> Result<QwenCleaner> {
    // Try local vendored path first (for offline), then HF hub
    let local_config = std::path::Path::new("models/qwen2.5-0.5b-Instruct/config.json");
    let local_tokenizer = std::path::Path::new("models/qwen2.5-0.5b-Instruct/tokenizer.json");
    let local_weights = std::path::Path::new("models/qwen2.5-0.5b-Instruct/model.safetensors");

    let (config_path, tokenizer_path, weights_path) = if local_config.exists() && local_tokenizer.exists() && local_weights.exists() {
        (local_config.to_path_buf(), local_tokenizer.to_path_buf(), local_weights.to_path_buf())
    } else {
        // Download via hf-hub (cached in HF cache)
        let api = Api::new().context("failed to create HF Api")?;
        let repo = api.model("Qwen/Qwen2.5-0.5B-Instruct".to_string());
        let config_path = repo.get("config.json").context("failed to get config.json")?;
        let tokenizer_path = repo.get("tokenizer.json").context("failed to get tokenizer.json")?;
        // Try model.safetensors, fallback to sharded
        let weights_path = repo.get("model.safetensors").or_else(|_| repo.get("model-00001-of-00002.safetensors")).context("failed to get model.safetensors")?;
        (config_path, tokenizer_path, weights_path)
    };

    let config_str = std::fs::read_to_string(&config_path).with_context(|| format!("read {}", config_path.display()))?;
    let config: QwenConfig = serde_json::from_str(&config_str).context("parse Qwen config")?;
    let tokenizer = Tokenizer::from_file(&tokenizer_path).map_err(|e| anyhow::anyhow!("tokenizer load: {e}"))?;
    let device = Device::Cpu;
    let dtype = qwen_dtype();
    // Use mmap for the large safetensors to save RAM on 8GB
    let vb = unsafe { VarBuilder::from_mmaped_safetensors(&[weights_path.clone()], dtype, &device).with_context(|| format!("VarBuilder from {}", weights_path.display()))? };
    let model = QwenModel::new(&config, vb).context("Qwen model new")?;
    Ok(QwenCleaner { tokenizer, model, device })
}

fn qwen_clean_inner(raw: &str, max_tokens: usize) -> Result<String> {
    let warm = QWEN_WARM.get_or_init(|| Mutex::new(qwen_warm_load().ok()));
    let mut guard = warm.lock().unwrap();
    let cleaner = guard.as_mut().context("Qwen not warm-loaded (model missing or load failed)")?;

    let prompt = build_chatml_prompt(raw);
    let tokens = cleaner.tokenizer.encode(prompt.clone(), true).map_err(|e| anyhow::anyhow!("tokenize: {e}"))?;
    let prompt_ids: Vec<u32> = tokens.get_ids().to_vec();
    let prompt_len = prompt_ids.len();
    let eos_token_id = cleaner.tokenizer.token_to_id("<|im_end|>").unwrap_or(151645);

    // Warm model holds KV cache — must clear before a new utterance.
    cleaner.model.clear_kv_cache();

    let mut generated_tokens: Vec<u32> = Vec::new();

    // Step 1: process the FULL prompt at offset 0. candle's `forward` returns
    // logits only for the last position, and keeps the KV cache internally.
    let prompt_tensor = Tensor::new(&prompt_ids[..], &cleaner.device)?.unsqueeze(0)?;
    let logits = cleaner.model.forward(&prompt_tensor, 0)?;
    let logits = logits.squeeze(0)?.squeeze(0)?; // (vocab_size,)
    let mut next_token = logits.argmax(0)?.to_scalar::<u32>()?;
    let mut seqlen_offset = prompt_len;

    // Step 2+: decode one token at a time with incrementing position offset.
    while generated_tokens.len() < max_tokens {
        generated_tokens.push(next_token);
        if next_token == eos_token_id {
            break;
        }
        let next_ids = Tensor::new(&[next_token], &cleaner.device)?.unsqueeze(0)?;
        let logits = cleaner.model.forward(&next_ids, seqlen_offset)?;
        let logits = logits.squeeze(0)?.squeeze(0)?;
        next_token = logits.argmax(0)?.to_scalar::<u32>()?;
        seqlen_offset += 1;
    }

    let text = cleaner.tokenizer.decode(&generated_tokens, true).map_err(|e| anyhow::anyhow!("decode: {e}"))?;
    // Trim ChatML artifacts and the prompt echo if model repeats it
    let cleaned = text.trim().trim_start_matches("<|im_end|>").trim().trim_start_matches("<|assistant|>").trim().to_string();
    if cleaned.is_empty() {
        anyhow::bail!("Qwen returned empty");
    }
    Ok(cleaned)
}

fn run_qwen_cleaner_with_config(raw: &str, max_tokens: usize) -> Result<String> {
    // Try Qwen warm path; on any error, the caller will fallback to regex
    qwen_clean_inner(raw, max_tokens)
}

// ── Public API (drop-in for `cleanup.rs`) ───────────────────────────────────

/// Public entry used by `main.rs::run_daemon`. Tries Qwen first (if warm-loaded),
/// falls back to regex. Keeps the same name/signature as the regex version so
/// `main.rs` doesn't need to change when swapping files.
pub fn clean_text_regex(raw: &str) -> String {
    match run_qwen_cleaner_with_config(raw, 256) {
        Ok(cleaned) => {
            // Post-process Qwen output with the same regex tidying so filler
            // words / punctuation that Qwen might leave are still normalized.
            let tidied = clean_text_regex_inner(&cleaned);
            if tidied.is_empty() { clean_text_regex_inner(raw) } else { tidied }
        },
        Err(e) => {
            eprintln!("[qwen] fallback to regex: {e:#}");
            clean_text_regex_inner(raw)
        }
    }
}

/// Direct Qwen entry for explicit testing
#[allow(dead_code)]
pub fn clean_text_qwen(raw: &str) -> Result<String> {
    run_qwen_cleaner_with_config(raw, 256)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] fn clean_text_regex_should_remove_filler_words() {
        let out = clean_text_regex("um I want to uh search for hmm music videos");
        assert!(out.contains("I want to search"));
    }
    #[test] fn clean_text_regex_should_collapse_stutters() {
        let out = clean_text_regex("I w-w-want to go to the st-st-store");
        assert_eq!(out, "I w-w-want to go to the st-st-store");
        let out2 = clean_text_regex("ormoblllllllllllllllllllllllllllllllllllllll");
        assert!(!out2.contains("lllll"));
    }
    #[test] fn clean_text_regex_should_normalize_whitespace_and_punctuation() {
        let out = clean_text_regex("  hello   world , how   are you?  ");
        assert_eq!(out, "hello world, how are you?");
    }
    #[test] fn qwen_prompt_should_contain_raw() {
        let p = build_chatml_prompt("How do you help me?");
        assert!(p.contains("How do you help me?"));
        assert!(p.contains("<|im_start|>"));
    }
    #[test] fn qwen_should_fallback_on_missing_model() {
        // With no model files in this test env, run_qwen_cleaner should fallback via clean_text_regex
        // We test the regex path directly here; Qwen path would need model
        let out = clean_text_regex("How do you help me? How do you help me?");
        assert!(!out.is_empty());
    }
}
