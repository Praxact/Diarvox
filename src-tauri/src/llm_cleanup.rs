//! SmolLM-135M cleanup — pure LLM post-processing for Whisper transcripts.
//!
//! Pure LLM, zero regex fallback. If the model fails to load or generate,
//! the transcript is returned as-is (or an error is logged) — no regex tidying.

use anyhow::{Context, Result};
use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::llama::{Cache, Config, Llama, LlamaConfig};
use std::sync::{Mutex, OnceLock};
use tokenizers::Tokenizer;

const SMOLLM_MODEL_ID: &str = "HuggingFaceTB/SmolLM-135M-Instruct";

// ── SmolLM warm state (Llama arch, CPU) ────────────────────────────────────

struct LlmCleaner {
    tokenizer: Tokenizer,
    model: Llama,
    device: Device,
    config: Config,
    cache: Cache,
    eos_token_id: u32,
}

static LLM_WARM: OnceLock<Mutex<Option<LlmCleaner>>> = OnceLock::new();

fn llm_dtype() -> DType {
    match std::env::var("QWEN_DTYPE")
        .unwrap_or_else(|_| "f32".into())
        .as_str()
    {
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

fn llm_warm_load() -> Result<LlmCleaner> {
    let local_config = std::path::Path::new("models/SmolLM-135M-Instruct/config.json");
    let local_tokenizer = std::path::Path::new("models/SmolLM-135M-Instruct/tokenizer.json");
    let local_weights = std::path::Path::new("models/SmolLM-135M-Instruct/model.safetensors");

    if !local_config.exists() || !local_tokenizer.exists() || !local_weights.exists() {
        anyhow::bail!("SmolLM model not found at models/SmolLM-135M-Instruct/ — run: hf download {} --local-dir models/SmolLM-135M-Instruct", SMOLLM_MODEL_ID);
    }
    let (config_path, tokenizer_path, weights_path) = (
        local_config.to_path_buf(),
        local_tokenizer.to_path_buf(),
        local_weights.to_path_buf(),
    );

    let config_str = std::fs::read_to_string(&config_path)
        .with_context(|| format!("read {}", config_path.display()))?;
    let llama_config: LlamaConfig =
        serde_json::from_str(&config_str).context("parse SmolLM config")?;
    let config = llama_config.into_config(false);
    let tokenizer = Tokenizer::from_file(&tokenizer_path)
        .map_err(|e| anyhow::anyhow!("tokenizer load: {e}"))?;
    let device = Device::Cpu;
    let dtype = llm_dtype();
    let vb = unsafe {
        VarBuilder::from_mmaped_safetensors(std::slice::from_ref(&weights_path), dtype, &device)
            .with_context(|| format!("VarBuilder from {}", weights_path.display()))?
    };
    let model = Llama::load(vb, &config).context("SmolLM model load")?;
    let cache = Cache::new(true, dtype, &config, &device)?;
    let eos_token_id = tokenizer.token_to_id("<|im_end|>").unwrap_or(128009);
    Ok(LlmCleaner {
        tokenizer,
        model,
        device,
        config,
        cache,
        eos_token_id,
    })
}

fn llm_clean_inner(raw: &str, max_tokens: usize) -> Result<String> {
    let warm = LLM_WARM.get_or_init(|| Mutex::new(llm_warm_load().ok()));
    let mut guard = warm.lock().unwrap();
    let cleaner = guard
        .as_mut()
        .context("SmolLM not warm-loaded (model missing or load failed)")?;

    cleaner.cache = Cache::new(true, llm_dtype(), &cleaner.config, &cleaner.device)?;

    let prompt = build_chatml_prompt(raw);
    let tokens = cleaner
        .tokenizer
        .encode(prompt.clone(), true)
        .map_err(|e| anyhow::anyhow!("tokenize: {e}"))?;
    let prompt_ids: Vec<u32> = tokens.get_ids().to_vec();
    let eos_token_id = cleaner.eos_token_id;
    let mut generated_tokens: Vec<u32> = Vec::new();

    let prompt_tensor = Tensor::new(&prompt_ids[..], &cleaner.device)?.unsqueeze(0)?;
    let logits = cleaner
        .model
        .forward(&prompt_tensor, 0, &mut cleaner.cache)?;
    let logits = logits.squeeze(0)?.squeeze(0)?;
    let mut next_token = logits.argmax(candle_core::D::Minus1)?.to_scalar::<u32>()?;
    let mut index_pos = prompt_ids.len();

    while generated_tokens.len() < max_tokens {
        generated_tokens.push(next_token);
        if next_token == eos_token_id {
            break;
        }
        let next_ids = Tensor::new(&[next_token], &cleaner.device)?.unsqueeze(0)?;
        let logits = cleaner
            .model
            .forward(&next_ids, index_pos, &mut cleaner.cache)?;
        let logits = logits.squeeze(0)?.squeeze(0)?;
        next_token = logits.argmax(candle_core::D::Minus1)?.to_scalar::<u32>()?;
        index_pos += 1;
    }

    let text = cleaner
        .tokenizer
        .decode(&generated_tokens, true)
        .map_err(|e| anyhow::anyhow!("decode: {e}"))?;
    let cleaned = text
        .trim()
        .trim_start_matches("<|im_end|>")
        .trim()
        .trim_start_matches("<|assistant|>")
        .trim()
        .to_string();
    if cleaned.is_empty() {
        anyhow::bail!("LLM returned empty");
    }
    Ok(cleaned)
}

// ── Public API ─────────────────────────────────────────────────────────────

/// Public entry used by `main.rs::run_daemon`. Pure LLM — no regex fallback.
/// Currently uncalled (daemon is in whisper-only test mode) — kept on disk for
/// when the LLM cleanup is re-enabled via one line in `main.rs`.
#[allow(dead_code)]
pub fn clean_text_regex(raw: &str) -> String {
    match llm_clean_inner(raw, 256) {
        Ok(cleaned) => cleaned,
        Err(e) => {
            eprintln!("[llm] error, returning raw: {e:#}");
            raw.trim().to_string()
        }
    }
}

/// Direct LLM entry for explicit testing
#[allow(dead_code)]
pub fn clean_text_llm(raw: &str) -> Result<String> {
    llm_clean_inner(raw, 256)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qwen_prompt_should_contain_raw() {
        let p = build_chatml_prompt("How do you help me?");
        assert!(p.contains("How do you help me?"));
        assert!(p.contains("<|im_start|>"));
    }
    #[test]
    fn qwen_should_error_on_missing_model_gracefully() {
        // With no model files, the LLM path should error and clean_text_regex should return raw.
        // If the 257MB model *is* present (as after `cargo test` after download), skip the heavy
        // 1-3s LLM inference in unit tests — the e2e `transcribe --qwen-test` covers it.
        if std::path::Path::new("models/SmolLM-135M-Instruct/model.safetensors").exists() {
            return;
        }
        let raw = "How do you help me? How do you help me?";
        let out = clean_text_regex(raw);
        assert_eq!(out, raw.trim());
    }
}
