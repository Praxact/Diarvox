use crate::audio::capture_until_stopped;
use crate::history;
use crate::history::HistoryEntry;
use crate::llm;
use crate::whisper;
use crate::workspace::{FileTranscriptionResult, SAMPLE_RATE};
use crate::AppState;
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tauri::State;
/// Result of a dashboard test dictation (3s capture, transcribed, never pasted).
#[derive(Debug, Clone, Serialize)]
pub struct TestDictationResult {
    pub transcript: String,
    pub latency_ms: u64,
}

/// Records ~3s on the configured mic and transcribes without pasting,
/// touching nothing else: no overlay, tray, or clipboard changes.
#[tauri::command]
pub(crate) async fn test_dictation(
    state: State<'_, Arc<AppState>>,
) -> Result<TestDictationResult, String> {
    let settings = state.settings.lock().clone();
    let mic = settings.mic_device_id.clone();
    let initial_prompt =
        (!settings.initial_prompt.trim().is_empty()).then_some(settings.initial_prompt.clone());
    let model_file = settings.whisper_model.clone();
    let provider = settings.whisper_provider.clone();
    let cleanup_settings = settings;
    // Snapshot the GPU verdict outside `spawn_blocking`: `state` is borrowed
    // for the command lifetime, but the blocking closure requires 'static.
    // A plain bool is Copy + 'static, so it crosses freely.
    let use_gpu = state.local_gpu_allowed();
    let (transcript, latency_ms) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(String, u64)> {
            let stop = Arc::new(AtomicBool::new(false));
            let stopper = Arc::clone(&stop);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                stopper.store(true, Ordering::Relaxed);
            });
            let t0 = Instant::now();
            let samples = capture_until_stopped(stop, mic, |_| {})?;
            let p = whisper::provider_for(&provider, &model_file, use_gpu)?;
            let transcript = p.transcribe(&samples, None, initial_prompt.as_deref())?;
            let cleanup = llm::clean_or_raw(transcript.trim(), &cleanup_settings);
            if let Some(warning) = &cleanup.warning {
                eprintln!(
                    "test dictation: cleanup skipped: {}",
                    llm::loggable_warning(warning)
                );
            }
            Ok((cleanup.text, t0.elapsed().as_millis() as u64))
        })
        .await
        .map_err(|e| format!("test task failed: {e}"))?
        .map_err(|e| e.to_string())?;
    Ok(TestDictationResult {
        transcript,
        latency_ms,
    })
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
            let transcript = p.transcribe(&samples, None, initial_prompt.as_deref())?;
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
