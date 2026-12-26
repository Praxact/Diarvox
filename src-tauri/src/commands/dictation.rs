use crate::audio::{capture_for, capture_for_with_echo_cancellation};
use crate::history;
use crate::history::HistoryEntry;
use crate::llm;
use crate::recordings::{self, SavedRecording};
use crate::whisper;
use crate::workspace::{FileTranscriptionResult, SAMPLE_RATE};
use crate::AppState;
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::State;

const TEST_DICTATION_DURATION: Duration = Duration::from_secs(3);

/// Result of a dashboard test dictation: 3s capture, STT, and optional cleanup.
/// Nothing is pasted.
#[derive(Debug, Clone, Serialize)]
pub struct TestDictationResult {
    /// STT output before cleanup.
    pub raw_transcript: String,
    /// Final output: cleaned text when cleanup applied, otherwise the raw text.
    pub transcript: String,
    pub cleanup_enabled: bool,
    pub cleanup_applied: bool,
    /// Sanitized reason cleanup fell back to the raw transcript.
    pub cleanup_warning: Option<String>,
    pub stt_latency_ms: u64,
    pub cleanup_latency_ms: u64,
}

fn empty_test_dictation(cleanup_enabled: bool) -> TestDictationResult {
    TestDictationResult {
        raw_transcript: String::new(),
        transcript: String::new(),
        cleanup_enabled,
        cleanup_applied: false,
        cleanup_warning: None,
        stt_latency_ms: 0,
        cleanup_latency_ms: 0,
    }
}

/// Record-tab transcription result plus any retained audio outcome.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RecordTranscriptionResult {
    #[serde(flatten)]
    pub transcription: FileTranscriptionResult,
    pub recording: Option<SavedRecording>,
    pub recording_error: Option<String>,
}

/// Saves opted-in Record audio without letting a storage failure discard the
/// transcript.
fn save_record_if_requested(
    keep_audio: bool,
    save: impl FnOnce() -> anyhow::Result<SavedRecording>,
) -> (Option<SavedRecording>, Option<String>) {
    if !keep_audio {
        return (None, None);
    }
    match save() {
        Ok(recording) => (Some(recording), None),
        Err(error) => {
            eprintln!("record: failed to save recording: {error:#}");
            (None, Some(format!("Could not save recording: {error:#}")))
        }
    }
}

/// Records 3s on the configured mic once capture is live, transcribes without
/// pasting, then runs cleanup when enabled. Touches nothing else: no overlay,
/// tray, history, or clipboard changes.
#[tauri::command]
pub(crate) async fn test_dictation(
    state: State<'_, Arc<AppState>>,
) -> Result<TestDictationResult, String> {
    let settings = state.settings.lock().clone();
    let mic = settings.mic_device_id.clone();
    let echo_cancellation = settings.dictation_echo_cancellation;
    let initial_prompt =
        (!settings.initial_prompt.trim().is_empty()).then_some(settings.initial_prompt.clone());
    let model_file = settings.whisper_model.clone();
    let provider = settings.whisper_provider.clone();
    let cleanup_settings = settings;
    // Snapshot the GPU verdict outside `spawn_blocking`: `state` is borrowed
    // for the command lifetime, but the blocking closure requires 'static.
    // A plain bool is Copy + 'static, so it crosses freely.
    let use_gpu = state.local_gpu_allowed();
    let result = tokio::task::spawn_blocking(move || -> anyhow::Result<TestDictationResult> {
        let captured = if echo_cancellation {
            println!("[AEC] enabled");
            capture_for_with_echo_cancellation(TEST_DICTATION_DURATION, mic, |_| {})?
        } else {
            println!("[AEC] disabled");
            capture_for(TEST_DICTATION_DURATION, mic, |_| {})?
        };
        let cleanup_enabled = cleanup_settings.llm_cleanup_enabled;
        if !captured.should_transcribe() {
            return Ok(empty_test_dictation(cleanup_enabled));
        }
        let p = whisper::provider_for(&provider, &model_file, use_gpu)?;
        let stt_started = Instant::now();
        let raw_transcript = p.transcribe(&captured.samples, None, initial_prompt.as_deref())?;
        let stt_latency_ms = stt_started.elapsed().as_millis() as u64;
        let cleanup_started = Instant::now();
        let cleanup = llm::clean_or_raw(raw_transcript.trim(), &cleanup_settings);
        let cleanup_latency_ms = if cleanup_enabled {
            cleanup_started.elapsed().as_millis() as u64
        } else {
            0
        };
        if let Some(warning) = &cleanup.warning {
            eprintln!(
                "test dictation: cleanup skipped: {}",
                llm::loggable_warning(warning)
            );
        }
        let cleanup_warning = cleanup
            .warning
            .as_deref()
            .map(llm::loggable_warning)
            .map(str::to_string);
        Ok(TestDictationResult {
            raw_transcript,
            transcript: cleanup.text,
            cleanup_enabled,
            cleanup_applied: cleanup.applied,
            cleanup_warning,
            stt_latency_ms,
            cleanup_latency_ms,
        })
    })
    .await
    .map_err(|e| format!("test task failed: {e}"))?
    .map_err(|e| e.to_string())?;
    Ok(result)
}

/// Transcribes browser-captured 16k mono samples (Record tab): the frontend
/// decodes + resamples with Web Audio, then hands the samples over invoke.
/// Same transcription + history path as the file flow, never pastes.
#[tauri::command]
pub(crate) async fn transcribe_samples(
    state: State<'_, Arc<AppState>>,
    samples: Vec<f32>,
    keep_audio: Option<bool>,
) -> Result<RecordTranscriptionResult, String> {
    if samples.is_empty() {
        return Err("no audio captured — record something first".to_string());
    }
    let settings = state.settings.lock().clone();
    let initial_prompt =
        (!settings.initial_prompt.trim().is_empty()).then_some(settings.initial_prompt.clone());
    let model_file = settings.whisper_model.clone();
    let provider = settings.whisper_provider.clone();
    // Cloned for the history entry below; the originals move into the task.
    let history_provider = provider.clone();
    let history_model = model_file.clone();
    let audio_secs = samples.len() as f32 / SAMPLE_RATE as f32;
    let (recording, recording_error) =
        save_record_if_requested(keep_audio.unwrap_or(false), || {
            recordings::save_record_wav(&samples)
        });
    let cleanup_settings = settings;
    // See test_dictation: snapshot the verdict outside `spawn_blocking`.
    let use_gpu = state.local_gpu_allowed();
    let (transcript, latency_ms) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(String, u64)> {
            let t0 = Instant::now();
            let p = whisper::provider_for(&provider, &model_file, use_gpu)?;
            let transcript = whisper::transcribe_if_speech(
                p.as_ref(),
                &samples,
                None,
                initial_prompt.as_deref(),
            )?;
            let cleanup = llm::clean_or_raw(transcript.trim(), &cleanup_settings);
            if let Some(warning) = &cleanup.warning {
                eprintln!(
                    "record: cleanup skipped: {}",
                    llm::loggable_warning(warning)
                );
            }
            Ok((cleanup.text, t0.elapsed().as_millis() as u64))
        })
        .await
        .map_err(|e| format!("transcription task failed: {e}"))?
        .map_err(|e| e.to_string())?;
    let entry = build_record_history_entry(
        crate::now_unix_ms(),
        &history_provider,
        &history_model,
        audio_secs,
        latency_ms,
        &transcript,
        recording.as_ref(),
    );
    if let Err(error) = history::append(entry) {
        eprintln!("record: history append failed: {error:#}");
    }
    Ok(RecordTranscriptionResult {
        transcription: FileTranscriptionResult {
            transcript: transcript.clone(),
            audio_secs,
            latency_ms,
            chars: transcript.chars().count(),
            // Record tab is single-utterance: no diarization, no segments.
            segments: Vec::new(),
            label_error: None,
        },
        recording,
        recording_error,
    })
}

fn build_record_history_entry(
    at_unix_ms: i64,
    provider: &str,
    model: &str,
    audio_secs: f32,
    latency_ms: u64,
    transcript: &str,
    recording: Option<&SavedRecording>,
) -> HistoryEntry {
    HistoryEntry {
        at_unix_ms,
        provider: provider.to_string(),
        model: model.to_string(),
        audio_secs,
        latency_ms,
        chars: transcript.chars().count(),
        transcript: transcript.to_string(),
        ok: !transcript.is_empty(),
        source: "record".into(),
        channel_count: 0,
        speaker_count: 0,
        consent_ack: false,
        recording_id: recording.map(|saved| saved.id.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_test_dictation_should_report_no_transcript_or_cleanup() {
        let result = empty_test_dictation(true);

        assert_eq!(result.raw_transcript, "");
        assert_eq!(result.transcript, "");
        assert!(result.cleanup_enabled);
        assert!(!result.cleanup_applied);
        assert_eq!(result.cleanup_warning, None);
        assert_eq!(result.stt_latency_ms, 0);
        assert_eq!(result.cleanup_latency_ms, 0);
    }

    /// The quick-action result is an unchecked `invoke` contract; keep its
    /// fields snake_case to match the TypeScript interface.
    #[test]
    fn test_dictation_result_should_serialize_snake_case() {
        let result = TestDictationResult {
            raw_transcript: "raw text".into(),
            transcript: "clean text".into(),
            cleanup_enabled: true,
            cleanup_applied: true,
            cleanup_warning: None,
            stt_latency_ms: 420,
            cleanup_latency_ms: 130,
        };
        let json = serde_json::to_string(&result).expect("serializes");
        for field in [
            "raw_transcript",
            "transcript",
            "cleanup_enabled",
            "cleanup_applied",
            "cleanup_warning",
            "stt_latency_ms",
            "cleanup_latency_ms",
        ] {
            assert!(
                json.contains(&format!("\"{field}\":")),
                "expected {field} in {json}"
            );
        }
        for camel in [
            "rawTranscript",
            "cleanupEnabled",
            "cleanupApplied",
            "cleanupWarning",
            "sttLatencyMs",
            "cleanupLatencyMs",
        ] {
            assert!(
                !json.contains(camel),
                "unexpected camelCase field {camel} in {json}"
            );
        }
    }

    #[test]
    fn save_record_if_requested_should_not_run_when_unchecked() {
        let (recording, error) = save_record_if_requested(false, || panic!("saver must not run"));

        assert!(recording.is_none());
        assert!(error.is_none());
    }

    #[test]
    fn save_record_if_requested_should_return_saved_recording() {
        let expected = SavedRecording {
            id: "record-1-0".into(),
            path: "recordings/record-1-0.wav".into(),
            size_bytes: 44,
        };

        let (recording, error) = save_record_if_requested(true, || Ok(expected.clone()));

        assert_eq!(recording, Some(expected));
        assert!(error.is_none());
    }

    #[test]
    fn save_record_if_requested_should_report_failure_without_panicking() {
        let (recording, error) =
            save_record_if_requested(true, || anyhow::bail!("simulated disk full"));

        assert!(recording.is_none());
        assert!(error
            .unwrap()
            .starts_with("Could not save recording: simulated disk full"));
    }

    #[test]
    fn record_history_entry_should_attach_recording_id_only_when_saved() {
        let saved = SavedRecording {
            id: "record-1-0".into(),
            path: "recordings/record-1-0.wav".into(),
            size_bytes: 44,
        };

        let with_audio = build_record_history_entry(
            42,
            "local",
            "ggml-base.en.bin",
            1.5,
            120,
            "hello",
            Some(&saved),
        );
        let without_audio =
            build_record_history_entry(42, "local", "ggml-base.en.bin", 1.5, 120, "hello", None);

        assert_eq!(with_audio.recording_id.as_deref(), Some("record-1-0"));
        assert_eq!(with_audio.source, "record");
        assert!(with_audio.ok);
        assert!(without_audio.recording_id.is_none());
    }

    #[test]
    fn record_transcription_result_should_flatten_transcription_fields() {
        let result = RecordTranscriptionResult {
            transcription: FileTranscriptionResult {
                transcript: "hello".into(),
                audio_secs: 1.0,
                latency_ms: 200,
                chars: 5,
                segments: Vec::new(),
                label_error: None,
            },
            recording: Some(SavedRecording {
                id: "record-1-0".into(),
                path: "recordings/record-1-0.wav".into(),
                size_bytes: 32_044,
            }),
            recording_error: None,
        };

        let json = serde_json::to_value(&result).unwrap();

        assert_eq!(json["transcript"], "hello");
        assert_eq!(json["audio_secs"], 1.0);
        assert_eq!(json["latency_ms"], 200);
        assert_eq!(json["chars"], 5);
        assert!(json["segments"].is_array());
        assert!(json["label_error"].is_null());
        assert_eq!(json["recording"]["id"], "record-1-0");
        assert!(json["recording_error"].is_null());
        assert!(json.get("transcription").is_none());
    }
}
