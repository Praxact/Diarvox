use std::sync::Arc;
use std::time::Instant;
use tauri::{Emitter, State};
use crate::AppState;
use crate::now_unix_ms;
use crate::audio_decode;
use crate::history;
use crate::history::HistoryEntry;
use crate::whisper;
use crate::workspace;
use crate::workspace::{FileTranscriptionResult, TranscribeProgress};
/// Transcribes an audio file from disk (Workspace page), reusing the
/// configured provider/model/prompt. Long files are chunked so progress is
/// real and each Whisper call stays in budget. Never pastes, never touches
/// the mic. History append is best-effort and never fails the transcription.
#[tauri::command]
pub(crate) async fn transcribe_audio_file(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
    path: String,
) -> Result<FileTranscriptionResult, String> {
    audio_decode::validate_audio_file(std::path::Path::new(&path))
        .map_err(|e| e.to_string())?;

    let settings = state.settings.lock().clone();
    let provider_name = settings.whisper_provider.clone();
    let model_file = settings.whisper_model.clone();
    // Cloned for the history entry below; the originals move into the task.
    let history_provider = provider_name.clone();
    let history_model = model_file.clone();
    let initial_prompt = (!settings.initial_prompt.trim().is_empty())
        .then_some(settings.initial_prompt.clone());
    // Snapshot here (see dictation.rs): the blocking closure requires 'static.
    let use_gpu = state.local_gpu_allowed();
    let job_id = format!(
        "file-{}-{}",
        std::path::Path::new(&path)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("audio"),
        now_unix_ms()
    );

    let (transcript, audio_secs, latency_ms) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(String, f32, u64)> {
            let t0 = Instant::now();
            let (samples, _) =
                audio_decode::decode_to_16k_mono(std::path::Path::new(&path))?;
            let chunks = workspace::chunk_samples(&samples, workspace::CHUNK_SECS);
            let total = chunks.len();
            let provider = whisper::provider_for(&provider_name, &model_file, use_gpu)?;
            let mut parts: Vec<String> = Vec::with_capacity(total);
            for (index, chunk) in chunks.iter().enumerate() {
                let _ = window.emit(
                    "workspace:transcribe-progress",
                    TranscribeProgress {
                        job_id: job_id.clone(),
                        chunk: index + 1,
                        chunks: total,
                        status: "transcribing".to_string(),
                    },
                );
                parts.push(provider.transcribe(chunk, None, initial_prompt.as_deref())?);
            }
            let _ = window.emit(
                "workspace:transcribe-progress",
                TranscribeProgress {
                    job_id: job_id.clone(),
                    chunk: total,
                    chunks: total,
                    status: "done".to_string(),
                },
            );
            let transcript = workspace::join_transcripts(&parts);
            let audio_secs = samples.len() as f32 / workspace::SAMPLE_RATE as f32;
            Ok((transcript, audio_secs, t0.elapsed().as_millis() as u64))
        })
        .await
        .map_err(|e| format!("transcription task failed: {e}"))?
        .map_err(|e| e.to_string())?;

    let chars = transcript.chars().count();
    let entry = HistoryEntry {
        at_unix_ms: now_unix_ms(),
        provider: history_provider,
        model: history_model,
        audio_secs,
        latency_ms,
        chars,
        transcript: transcript.clone(),
        ok: !transcript.is_empty(),
    };
    if let Err(error) = history::append(entry) {
        eprintln!("workspace: history append failed: {error:#}");
    }

    Ok(FileTranscriptionResult {
        transcript,
        audio_secs,
        latency_ms,
        chars,
    })
}
