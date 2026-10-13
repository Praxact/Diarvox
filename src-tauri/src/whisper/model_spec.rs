//! Model requirements derived from a whisper model file.
//!
//! Every whisper `.bin` carries its architecture in a 48-byte ggml header,
//! so weights, KV cache and compute buffers can be computed from the model
//! itself rather than a hand-maintained table. Every value here is a property
//! of the model, so the same answer comes out on every machine.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModelRequirements {
    /// Weight bytes on disk, from the file length.
    pub file_bytes: u64,
    /// Peak memory the process needs: weights plus KV cache plus compute buffers.
    /// `None` when the file is too short to hold a header.
    pub peak_bytes: Option<u64>,
}

/// ggml writes its magic as a native-endian `uint32`, so on little-endian hosts
/// the file begins with the bytes of `0x67676d6c` — `"lmgg"`, the reverse of
/// `"ggml"`. Every local model file starts that way. Comparing against `b"ggml"`
/// directly rejects all of them on Windows.
fn has_ggml_magic(header: &[u8]) -> bool {
    const MAGIC: u32 = 0x6767_6d6c;
    match header[..4].try_into() {
        Ok(bytes) => u32::from_le_bytes(bytes) == MAGIC,
        Err(_) => false,
    }
}

/// Encoder context length. Fixed at 1500 frames (30s) across every whisper model
/// shipped, and confirmed in the ggml headers of all six local files.
const N_AUDIO_CTX: i32 = 1500;

/// Decoder context length, likewise fixed at 448.
const N_TEXT_CTX: i32 = 448;

/// Bytes per KV element. `ftype == 1` means the weights are f16, and whisper
/// allocates its KV cache at the same precision.
const KV_BYTES_PER_ELEM: u64 = 2;

/// Padding whisper adds on top of the raw KV tensors (alignment, and the
/// padded cross-attention window). Derived from whisper's own
/// `whisper_init_state` output on large-v3, which reported 251.66 MB cross and
/// 83.89 MB self against 234.38 MB and 70.00 MB of raw tensors.
const KV_PADDING_FACTOR: f64 = 1.2;

/// Base compute-buffer size at 80 mel bands, from whisper's own
/// `whisper_init_state` totals (`conv + encode + cross + decode`): 159.8 MB on
/// `small`, 179.1 MB on `large-v3`. Barely a function of weight size — the
/// buffers are dominated by the decode step, which costs about the same whatever
/// the model weighs — so scaling them by file size badly over-budgeted
/// `large-v3` at 3.8 GB of buffers for a 179 MB need.
const COMPUTE_BUFFER_BASE: f64 = 160.0 * 1_048_576.0;

/// Mel bands at which `COMPUTE_BUFFER_BASE` was measured. 80 for the classic
/// models, 128 for large-v3.
const COMPUTE_BUFFER_BASE_MELS: f64 = 80.0;

/// Multiplies the base compute-buffer figure. whisper's two observations imply
/// 160 -> 179 MB for 80 -> 128 bands (1.12x), while this scales linearly (1.6x),
/// which over-estimates. Over-estimating is the safe direction for a memory
/// gate: it warns on machines that would in fact have been fine.
const COMPUTE_BUFFER_FACTOR: f64 = 1.6;

/// Weights are stored at `ftype` precision: 1 is f16 (2 bytes), 2+ are quantized
/// (1 byte). Used only as a sanity check against the real file length — the file
/// is authoritative, since quantization blocks carry per-block scales.
fn expected_weight_bytes(
    n_vocab: i32,
    audio_state: i32,
    audio_layer: i32,
    text_state: i32,
    text_layer: i32,
    ftype: i32,
) -> u64 {
    let bytes_per_weight = if ftype == 1 { 2 } else { 1 };
    let params = (n_vocab * audio_state
        + audio_layer * 2 * audio_state * audio_state
        + text_state
        + text_layer * 2 * text_state * text_state) as u64;
    params * bytes_per_weight
}

#[derive(Debug, Clone, Copy)]
struct HeaderVocab {
    n_vocab: i32,
    audio_state: i32,
    audio_layer: i32,
    text_state: i32,
    text_layer: i32,
    n_mels: i32,
    ftype: i32,
}

impl HeaderVocab {
    fn parse(header: &[u8]) -> Option<Self> {
        const HEADER_BYTES: usize = 4 + 11 * 4;
        if header.len() < HEADER_BYTES || !has_ggml_magic(header) {
            return None;
        }
        let int_at = |i: usize| -> Option<i32> {
            let start = 4 + i * 4;
            Some(i32::from_le_bytes(
                header.get(start..start + 4)?.try_into().ok()?,
            ))
        };
        let spec = Self {
            n_vocab: int_at(0)?,
            audio_state: int_at(2)?,
            audio_layer: int_at(4)?,
            text_state: int_at(6)?,
            text_layer: int_at(8)?,
            n_mels: int_at(9)?,
            ftype: int_at(10)?,
        };
        // A zero or negative dimension means the file is not a whisper model,
        // whatever its magic says. Guards against truncated or foreign blobs.
        let sane = [
            spec.n_vocab,
            spec.audio_state,
            spec.audio_layer,
            spec.text_state,
            spec.text_layer,
            spec.n_mels,
        ]
        .iter()
        .all(|&v| v > 0);
        sane.then_some(spec)
    }
}

impl ModelRequirements {
    /// Parses the 48-byte ggml header of a whisper model.
    ///
    /// Layout: the `0x67676d6c` magic followed by `n_vocab`, `n_audio_ctx`,
    /// `n_audio_state`, `n_audio_head`, `n_audio_layer`, `n_text_ctx`,
    /// `n_text_state`, `n_text_head`, `n_text_layer`, `n_mels`, `ftype` as i32s.
    /// Returns `None` for a short, foreign, or implausibly-headed file rather than
    /// guessing — callers fall back to the file length alone.
    pub(crate) fn from_header(header: &[u8], file_bytes: u64) -> Self {
        let parsed = HeaderVocab::parse(header).map(|kv| {
            let weights = expected_weight_bytes(
                kv.n_vocab,
                kv.audio_state,
                kv.audio_layer,
                kv.text_state,
                kv.text_layer,
                kv.ftype,
            );
            // KV cache has two distinct parts, per whisper's `kv self` / `kv cross`:
            //   - cross: encoder layers hold keys+values for all `n_audio_ctx` frames
            //   - self:  decoder layers hold keys+values for the `n_text_ctx` frames
            // Both are at the model's KV precision, then padded.
            let kv_elems = kv.audio_layer as u64 * kv.audio_state as u64 * N_AUDIO_CTX as u64 * 2
                + kv.text_layer as u64 * kv.text_state as u64 * N_TEXT_CTX as u64 * 2;
            let kv_cache = (kv_elems as f64 * KV_BYTES_PER_ELEM as f64 * KV_PADDING_FACTOR) as u64;
            let compute = (COMPUTE_BUFFER_BASE
                * (kv.n_mels as f64 / COMPUTE_BUFFER_BASE_MELS)
                * COMPUTE_BUFFER_FACTOR) as u64;
            // The file length is authoritative for weights; the header-derived
            // figure is a cross-check that can only help.
            weights.max(file_bytes) + kv_cache + compute
        });
        Self {
            file_bytes,
            peak_bytes: parsed,
        }
    }

    /// `true` when the header parsed and the file is a plausible whisper model.
    pub(crate) fn is_recognised(&self) -> bool {
        self.peak_bytes.is_some()
    }
}

fn read_header(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut header = vec![0u8; 4 + 11 * 4];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    Some(header)
}

/// Reads the requirements of the model at `path`.
pub(crate) fn model_requirements(path: &std::path::Path) -> ModelRequirements {
    let Ok(meta) = std::fs::metadata(path) else {
        return ModelRequirements {
            file_bytes: 0,
            peak_bytes: None,
        };
    };
    let file_bytes = meta.len();
    let header = read_header(path).unwrap_or_default();
    ModelRequirements::from_header(&header, file_bytes)
}

#[cfg(test)]
mod tests {
    use super::super::catalog::find_whisper_model_path_for_file;
    use super::super::testutil::synthetic_header;
    use super::*;

    #[test]
    fn real_model_files_should_parse() {
        for model in [
            "ggml-tiny.bin",
            "ggml-base.en.bin",
            "ggml-small.en.bin",
            "ggml-medium.en.bin",
        ] {
            let path = find_whisper_model_path_for_file(model);
            if !path.exists() {
                continue;
            }
            let requirements = model_requirements(&path);
            assert!(
                requirements.is_recognised(),
                "{model} should parse; magic rejected"
            );
            assert!(
                requirements.peak_bytes.unwrap_or(0) >= requirements.file_bytes,
                "{model} peak must cover its weights"
            );
        }
    }

    #[test]
    fn header_parse_should_reject_foreign_and_truncated_files() {
        assert!(HeaderVocab::parse(b"").is_none());
        assert!(HeaderVocab::parse(b"not a whisper model at all!!").is_none());
        let mut short = vec![0u8; 20];
        short[..4].copy_from_slice(&0x6767_6d6c_u32.to_le_bytes());
        assert!(HeaderVocab::parse(&short).is_none(), "truncated header");
    }

    #[test]
    fn header_parse_should_reject_zero_dimensions() {
        assert!(HeaderVocab::parse(&synthetic_header(0, 1024, 24, 1024, 24, 80, 1)).is_none());
    }

    #[test]
    fn header_parse_should_read_real_medium_dimensions() {
        let kv = HeaderVocab::parse(&synthetic_header(51864, 1024, 24, 1024, 24, 80, 1))
            .expect("synthetic medium header should parse");
        assert_eq!(
            (kv.audio_state, kv.audio_layer, kv.text_layer, kv.ftype),
            (1024, 24, 24, 1)
        );
    }

    #[test]
    fn requirements_should_grow_with_the_model() {
        let tiny = ModelRequirements::from_header(
            &synthetic_header(51865, 384, 4, 384, 4, 80, 1),
            74 * 1_048_576,
        );
        let medium = ModelRequirements::from_header(
            &synthetic_header(51864, 1024, 24, 1024, 24, 80, 1),
            1463 * 1_048_576,
        );
        let large = ModelRequirements::from_header(
            &synthetic_header(51866, 1280, 32, 1280, 32, 128, 1),
            2952 * 1_048_576,
        );
        let peak = |r: ModelRequirements| r.peak_bytes.expect("header parses");
        assert!(peak(tiny) < peak(medium));
        assert!(peak(medium) < peak(large));
        assert!(large.is_recognised());
    }

    #[test]
    fn peak_should_exceed_file_size_for_a_real_model() {
        let file_bytes = 2952 * 1_048_576_u64;
        let peak = ModelRequirements::from_header(
            &synthetic_header(51866, 1280, 32, 1280, 32, 128, 1),
            file_bytes,
        )
        .peak_bytes
        .expect("header parses");
        assert!(
            peak > file_bytes,
            "peak {peak} must exceed weights {file_bytes}"
        );
        assert!(
            peak < file_bytes * 2,
            "peak {peak} should stay within 2x weights"
        );
    }

    #[test]
    fn unrecognised_file_should_report_no_peak() {
        let req = ModelRequirements::from_header(b"garbage", 1024);
        assert!(!req.is_recognised());
        assert_eq!(req.file_bytes, 1024);
    }
}
