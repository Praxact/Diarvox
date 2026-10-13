//! Helpers shared by more than one module's tests.

use anyhow::{Context, Result};
use std::path::Path;

use super::catalog::find_whisper_model_path_for_file;
use super::model_spec::model_requirements;

pub(super) fn load_test_wav_16k(path: &Path) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path)
        .with_context(|| format!("failed to open WAV: {}", path.display()))?;
    let spec = reader.spec();
    if spec.sample_rate != 16000 || spec.channels != 1 {
        anyhow::bail!(
            "expected 16k mono, got {}Hz x {}ch",
            spec.sample_rate,
            spec.channels
        );
    }
    let samples: Vec<f32> = reader
        .samples::<i16>()
        .map(|s| s.map(|v| v as f32 / 32768.0))
        .collect::<Result<Vec<_>, _>>()
        .context("failed to decode WAV samples")?;
    if samples.is_empty() {
        anyhow::bail!("audio file contains no samples: {}", path.display());
    }
    Ok(samples)
}

pub(super) fn synthetic_header(
    n_vocab: i32,
    audio_state: i32,
    audio_layer: i32,
    text_state: i32,
    text_layer: i32,
    n_mels: i32,
    ftype: i32,
) -> Vec<u8> {
    let values = [
        n_vocab,
        1500,
        audio_state,
        audio_state / 64,
        audio_layer,
        448,
        text_state,
        text_state / 64,
        text_layer,
        n_mels,
        ftype,
    ];
    let mut header = 0x6767_6d6c_u32.to_le_bytes().to_vec();
    for value in values {
        header.extend_from_slice(&value.to_le_bytes());
    }
    header
}

pub(super) fn peak_for(model: &str) -> u64 {
    model_requirements(&find_whisper_model_path_for_file(model))
        .peak_bytes
        .unwrap_or_else(|| panic!("{model} should resolve via find_whisper_model_path_for_file"))
}
