//! Workspace file transcription: chunking plus the IPC result/progress shapes.
//!
//! Long files are split into fixed windows so each Whisper call stays inside
//! the length-scaled `transcribe_timeout` budget and the frontend gets real
//! per-chunk progress. v1 uses no overlap (RISK-004).

use serde::Serialize;

use crate::whisper::{WhisperSegment, SEGMENTS_REQUIRED_ERROR};

/// 16kHz mono input rate, matching `audio_decode::TARGET_SAMPLE_RATE`.
pub(crate) const SAMPLE_RATE: u32 = 16000;

/// v1 chunk length: 5 minutes. Keeps each CLI call well inside the timeout
/// scaling while bounding the per-chunk progress granularity.
pub(crate) const CHUNK_SECS: u32 = 300;

/// Splits 16k mono `samples` into `chunk_secs` windows (borrowed, no copy).
/// A trailing remainder becomes its own final chunk; empty input yields none.
/// A `chunk_secs` of 0 disables chunking and yields the whole clip as one chunk.
pub(crate) fn chunk_samples(samples: &[f32], chunk_secs: u32) -> Vec<&[f32]> {
    if samples.is_empty() {
        return Vec::new();
    }
    if chunk_secs == 0 {
        return vec![samples];
    }
    let window = chunk_secs as usize * SAMPLE_RATE as usize;
    samples.chunks(window).filter(|c| !c.is_empty()).collect()
}

/// Frontend result of `transcribe_audio_file` (serde camelCase over invoke).
#[derive(Debug, Clone, Serialize)]
pub struct FileTranscriptionResult {
    pub transcript: String,
    pub audio_secs: f32,
    pub latency_ms: u64,
    pub chars: usize,
    /// Timestamped transcript segments (chunk-offset applied) for speaker
    /// merging and label retries. Empty for cloud providers (plain-JSON
    /// transcriptions carry no segment times in v1).
    pub segments: Vec<WhisperSegment>,
    /// Set when speaker labels were requested but the labeling pass failed.
    /// The transcript is still the full plain text; the frontend offers a
    /// labels-only retry. None on full success or when labels are off.
    pub label_error: Option<String>,
}

/// Progress event payload for `workspace:transcribe-progress`.
/// `status` is one of `transcribing`, `labeling`, or `done`; `source` is
/// the originating tab (`file` or `url`) so the frontend routes events to
/// the right queue when both tabs run.
#[derive(Debug, Clone, Serialize)]
pub struct TranscribeProgress {
    pub job_id: String,
    pub chunk: usize,
    pub chunks: usize,
    pub status: String,
    pub source: String,
}

/// Joins per-chunk transcripts, skipping empty chunks without stray spaces.
pub(crate) fn join_transcripts(parts: &[String]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Local transcriptions always use the segment path to preserve existing
/// chunk/merge behavior; cloud paths request segments only for labels.
pub(crate) fn should_request_segments(provider: &str, want_labels: bool) -> bool {
    provider == "local" || want_labels
}

/// Exact error to return when labels were requested but the transcript has no
/// complete timestamped segments to label.
pub(crate) fn speaker_labels_error(
    segments: &[WhisperSegment],
    all_timestamped: bool,
) -> Option<String> {
    if all_timestamped && !segments.is_empty() {
        None
    } else {
        Some(SEGMENTS_REQUIRED_ERROR.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(secs: usize) -> Vec<f32> {
        vec![0.1; secs * SAMPLE_RATE as usize]
    }

    #[test]
    fn chunking_short_clip_should_yield_single_chunk() {
        let audio = samples(60);
        let chunks = chunk_samples(&audio, CHUNK_SECS);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].len(), audio.len());
    }

    #[test]
    fn chunking_exact_multiple_should_yield_full_chunks() {
        let audio = samples(CHUNK_SECS as usize * 2);
        let chunks = chunk_samples(&audio, CHUNK_SECS);
        assert_eq!(chunks.len(), 2);
        assert!(chunks
            .iter()
            .all(|c| c.len() == CHUNK_SECS as usize * SAMPLE_RATE as usize));
    }

    #[test]
    fn chunking_remainder_should_become_final_chunk() {
        let audio = samples(CHUNK_SECS as usize + 10);
        let chunks = chunk_samples(&audio, CHUNK_SECS);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[1].len(), 10 * SAMPLE_RATE as usize);
        let total: usize = chunks.iter().map(|c| c.len()).sum();
        assert_eq!(total, audio.len());
    }

    #[test]
    fn chunking_empty_input_should_yield_no_chunks() {
        assert!(chunk_samples(&[], CHUNK_SECS).is_empty());
    }

    #[test]
    fn chunking_zero_secs_should_fall_back_to_whole_clip() {
        let audio = samples(5);
        let chunks = chunk_samples(&audio, 0);
        assert_eq!(chunks.len(), 1);
    }

    #[test]
    fn join_should_skip_empty_chunks_without_stray_spaces() {
        let joined = join_transcripts(&[
            "  hello world  ".to_string(),
            String::new(),
            "   ".to_string(),
            "next part".to_string(),
        ]);
        assert_eq!(joined, "hello world next part");
    }

    #[test]
    fn should_request_segments_should_keep_local_path_and_gate_cloud_on_labels() {
        assert!(should_request_segments("local", false));
        assert!(!should_request_segments("groq", false));
        assert!(should_request_segments("groq", true));
    }

    #[test]
    fn speaker_labels_error_should_be_none_for_complete_timestamped_segments() {
        let segments = vec![WhisperSegment {
            start_secs: 0.0,
            end_secs: 1.0,
            text: "hello".into(),
        }];

        assert_eq!(speaker_labels_error(&segments, true), None);
    }

    #[test]
    fn speaker_labels_error_should_report_missing_segments() {
        let error =
            speaker_labels_error(&[], true).expect("labels cannot be built without segments");

        assert_eq!(error, crate::whisper::SEGMENTS_REQUIRED_ERROR);
    }

    #[test]
    fn speaker_labels_error_should_report_partial_segments() {
        let segments = vec![WhisperSegment {
            start_secs: 0.0,
            end_secs: 1.0,
            text: "hello".into(),
        }];

        assert!(speaker_labels_error(&segments, false).is_some());
    }

    /// Full file pipeline (decode → chunk → local provider → join) on the
    /// speech fixture. Slow (spawns whisper-cli) — `#[ignore]`d like the
    /// other CLI tests; run explicitly for TEST-003.
    #[test]
    #[ignore]
    fn transcribe_fixture_end_to_end_should_return_transcript() {
        let wav = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("probes")
            .join("speech_test.wav");
        if !wav.exists() {
            eprintln!("SKIP: speech_test.wav missing");
            return;
        }
        if !crate::whisper::find_whisper_cli_path().exists() {
            eprintln!("SKIP: whisper-cli missing");
            return;
        }
        if !crate::whisper::find_whisper_model_path_for_file("ggml-base.en.bin").exists() {
            eprintln!("SKIP: ggml-base.en.bin missing");
            return;
        }
        let (samples, _) = crate::audio_decode::decode_to_16k_mono(&wav).expect("decode fixture");
        let chunks = chunk_samples(&samples, CHUNK_SECS);
        assert_eq!(chunks.len(), 1, "short fixture must be one chunk");
        let provider = crate::whisper::provider_for("local", "ggml-base.en.bin", true)
            .expect("local provider");
        let parts: Vec<String> = chunks
            .iter()
            .map(|chunk| provider.transcribe(chunk, None, None).expect("transcribe"))
            .collect();
        let transcript = join_transcripts(&parts);
        assert!(
            !transcript.trim().is_empty(),
            "speech fixture should transcribe to non-empty text"
        );
    }
}
