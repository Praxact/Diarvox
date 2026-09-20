use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use serde::Serialize;
use tauri::State;
use crate::AppState;
use crate::audio::capture_until_stopped;
use crate::whisper;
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
    let initial_prompt = (!settings.initial_prompt.trim().is_empty())
        .then_some(settings.initial_prompt.clone());
    let model_file = settings.whisper_model.clone();
    let provider = settings.whisper_provider.clone();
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
            Ok((transcript.trim().to_string(), t0.elapsed().as_millis() as u64))
        })
        .await
        .map_err(|e| format!("test task failed: {e}"))?
        .map_err(|e| e.to_string())?;
    Ok(TestDictationResult {
        transcript,
        latency_ms,
    })
}
