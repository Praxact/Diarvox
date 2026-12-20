use crate::audio::{capture_for, capture_for_with_echo_cancellation};
use crate::history;
use crate::history::HistoryEntry;
use crate::llm;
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
) -> Result<FileTranscriptionResult, String> {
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
    let entry = HistoryEntry {
        at_unix_ms: crate::now_unix_ms(),
        provider: history_provider,
        model: history_model,
        audio_secs,
        latency_ms,
        chars: transcript.chars().count(),
        transcript: transcript.clone(),
        ok: !transcript.is_empty(),
        source: "record".into(),
        channel_count: 0,
        speaker_count: 0,
        consent_ack: false,
    };
    if let Err(error) = history::append(entry) {
        eprintln!("record: history append failed: {error:#}");
    }
    Ok(FileTranscriptionResult {
        transcript: transcript.clone(),
        audio_secs,
        latency_ms,
        chars: transcript.chars().count(),
        // Record tab is single-utterance: no diarization, no segments.
        segments: Vec::new(),
        label_error: None,
    })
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
}
