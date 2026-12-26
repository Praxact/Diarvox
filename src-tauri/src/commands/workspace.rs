use crate::audio;
use crate::audio_decode;
use crate::history;
use crate::history::HistoryEntry;
use crate::nemotron;
use crate::now_unix_ms;
use crate::whisper;
use crate::workspace;
use crate::workspace::{FileTranscriptionResult, TranscribeProgress};
use crate::AppState;
use std::sync::Arc;
use std::time::Instant;
use tauri::{Emitter, State};
/// Transcribes an audio file from disk (Workspace page), reusing the
/// configured provider/model/prompt. Long files are chunked so progress is
/// real and each Whisper call stays in budget. Never pastes, never touches
/// the mic. History append is best-effort and never fails the transcription.
#[tauri::command]
pub(crate) async fn transcribe_audio_file(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
    path: String,
    speaker_labels: Option<bool>,
) -> Result<FileTranscriptionResult, String> {
    audio_decode::validate_audio_file(std::path::Path::new(&path)).map_err(|e| e.to_string())?;

    transcribe_file_job(window, state, path, speaker_labels, "file".to_string()).await
}

/// Downloads audio from an http(s) URL to a temp file, then runs the same
/// file pipeline. Extension comes from the URL path (decode needs it);
/// downloads are capped at the file size limit.
#[tauri::command]
pub(crate) async fn transcribe_audio_url(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
    url: String,
    speaker_labels: Option<bool>,
) -> Result<FileTranscriptionResult, String> {
    use futures_util::StreamExt;
    use std::io::Write;

    let parsed: reqwest::Url = url
        .parse()
        .map_err(|_| "Enter a valid http(s) URL.".to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Enter a valid http(s) URL.".to_string());
    }
    let ext = parsed
        .path()
        .rsplit('.')
        .next()
        .unwrap_or("")
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if !audio_decode::extension_allowed(std::path::Path::new(&format!("x.{ext}"))) {
        return Err(
            "URL must end in a supported audio type — use one of: wav, mp3, m4a, ogg, mp4, aac, flac"
                .to_string(),
        );
    }

    let client = reqwest::Client::new();
    let resp = client
        .get(parsed)
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", resp.status()));
    }
    if resp
        .content_length()
        .is_some_and(|len| len > audio_decode::MAX_FILE_BYTES)
    {
        return Err("Download too large (max 500 MB).".to_string());
    }

    let tmp = std::env::temp_dir().join(format!("diarvox-url-{}.{}", crate::now_unix_ms(), ext));
    let mut file_out =
        std::fs::File::create(&tmp).map_err(|e| format!("Failed to stage download: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("Download failed: {e}"))?;
        downloaded += chunk.len() as u64;
        if downloaded > audio_decode::MAX_FILE_BYTES {
            drop(file_out);
            let _ = std::fs::remove_file(&tmp);
            return Err("Download too large (max 500 MB).".to_string());
        }
        file_out
            .write_all(&chunk)
            .map_err(|e| format!("Failed to stage download: {e}"))?;
    }
    drop(file_out);

    let result = transcribe_file_job(
        window,
        state,
        tmp.to_string_lossy().into_owned(),
        speaker_labels,
        "url".to_string(),
    )
    .await;
    let _ = std::fs::remove_file(&tmp);
    result
}

async fn transcribe_file_job(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
    path: String,
    speaker_labels: Option<bool>,
    source: String,
) -> Result<FileTranscriptionResult, String> {
    let settings = state.settings.lock().clone();
    let provider_name = settings.whisper_provider.clone();
    let model_file = settings.whisper_model.clone();
    // Cloned for the history entry below; the originals move into the task.
    let history_provider = provider_name.clone();
    let history_model = model_file.clone();
    // Explicit per-call choice wins (workspace tab switches); otherwise the
    // global Models-page default applies. Frontend tabs always pass a value.
    let want_labels = speaker_labels.unwrap_or(settings.speaker_labels);
    let request_segments = workspace::should_request_segments(&provider_name, want_labels);
    let initial_prompt =
        (!settings.initial_prompt.trim().is_empty()).then_some(settings.initial_prompt.clone());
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
    // Cloned up front: the transcribe closure below moves them.
    let label_window = window.clone();
    let label_job_id = job_id.clone();
    let label_source = source.clone();
    let path_for_diar = path.clone();

    let (transcript, segments, all_timestamped, audio_secs, latency_ms) =
        tokio::task::spawn_blocking(
            move || -> anyhow::Result<(String, Vec<whisper::WhisperSegment>, bool, f32, u64)> {
                let t0 = Instant::now();
                let (samples, _) = audio_decode::decode_to_16k_mono(std::path::Path::new(&path))?;
                let chunks = workspace::chunk_samples(&samples, workspace::CHUNK_SECS);
                let total = chunks.len();
                let provider = whisper::provider_for(&provider_name, &model_file, use_gpu)?;
                let mut parts: Vec<String> = Vec::with_capacity(total);
                let mut segments_all: Vec<whisper::WhisperSegment> = Vec::new();
                let mut all_timestamped = true;
                for (index, chunk) in chunks.iter().enumerate() {
                    let _ = window.emit(
                        "workspace:transcribe-progress",
                        TranscribeProgress {
                            job_id: job_id.clone(),
                            chunk: index + 1,
                            chunks: total,
                            status: "transcribing".to_string(),
                            source: source.clone(),
                        },
                    );
                    for region in audio::speech_regions(chunk) {
                        if !request_segments {
                            parts.push(whisper::transcribe_if_speech(
                                provider.as_ref(),
                                region.samples,
                                None,
                                initial_prompt.as_deref(),
                            )?);
                            continue;
                        }
                        match whisper::transcribe_segments_if_speech(
                            provider.as_ref(),
                            region.samples,
                            None,
                            initial_prompt.as_deref(),
                        )? {
                            Some((part, mut chunk_segments)) => {
                                let offset =
                                    index as f32 * workspace::CHUNK_SECS as f32 + region.start_secs;
                                for seg in chunk_segments.iter_mut() {
                                    seg.start_secs += offset;
                                    seg.end_secs += offset;
                                }
                                parts.push(part);
                                segments_all.extend(chunk_segments);
                            }
                            None => {
                                all_timestamped = false;
                                parts.push(whisper::transcribe_if_speech(
                                    provider.as_ref(),
                                    region.samples,
                                    None,
                                    initial_prompt.as_deref(),
                                )?);
                            }
                        }
                    }
                }
                let _ = window.emit(
                    "workspace:transcribe-progress",
                    TranscribeProgress {
                        job_id: job_id.clone(),
                        chunk: total,
                        chunks: total,
                        status: "done".to_string(),
                        source: source.clone(),
                    },
                );
                let transcript = workspace::join_transcripts(&parts);
                let audio_secs = samples.len() as f32 / workspace::SAMPLE_RATE as f32;
                Ok((
                    transcript,
                    segments_all,
                    all_timestamped,
                    audio_secs,
                    t0.elapsed().as_millis() as u64,
                ))
            },
        )
        .await
        .map_err(|e| format!("transcription task failed: {e}"))?
        .map_err(|e| e.to_string())?;

    // Speaker-label pass: one whole-file diarization (never per chunk —
    // arrival-ordered channels would reset identities), then merge.
    // Labels are enrichment: any failure keeps the plain transcript.
    let (transcript, label_error) = if want_labels && !transcript.is_empty() {
        if let Some(error) = workspace::speaker_labels_error(&segments, all_timestamped) {
            (transcript, Some(error))
        } else {
            let _ = label_window.emit(
                "workspace:transcribe-progress",
                TranscribeProgress {
                    job_id: label_job_id.clone(),
                    chunk: 0,
                    chunks: 0,
                    status: "labeling".to_string(),
                    source: label_source.clone(),
                },
            );
            let diarized = tokio::task::spawn_blocking(move || {
                nemotron::diarize_file(std::path::Path::new(&path_for_diar), audio_secs)
            })
            .await
            .map_err(|e| format!("labeling task failed: {e}"))?;
            match diarized {
                Ok(speakers) => (nemotron::apply_speaker_labels(&segments, &speakers), None),
                Err(error) => (transcript, Some(error.to_string())),
            }
        }
    } else {
        (transcript, None)
    };

    let chars = transcript.chars().count();
    // History logs the attempt honestly: the transcript as delivered, plus a
    // provenance note when labels were requested but unavailable.
    let history_transcript = match &label_error {
        Some(message) => format!("{transcript}\n\n[Speaker labels unavailable: {message}]"),
        None => transcript.clone(),
    };
    let entry = HistoryEntry {
        at_unix_ms: now_unix_ms(),
        provider: history_provider,
        model: history_model,
        audio_secs,
        latency_ms,
        chars,
        transcript: history_transcript,
        ok: !transcript.is_empty(),
        source: label_source,
        channel_count: 0,
        speaker_count: 0,
        consent_ack: false,
        recording_id: None,
    };
    if let Err(error) = history::append(entry) {
        eprintln!("workspace: history append failed: {error:#}");
    }

    Ok(FileTranscriptionResult {
        transcript,
        audio_secs,
        latency_ms,
        chars,
        segments,
        label_error,
    })
}

/// Re-runs only the speaker-label pass for a previous transcription, reusing
/// its timestamped segments — no re-download, no re-transcription. The staged
/// file must still exist (file imports); URL retry re-runs the whole item
/// instead because its temp download is already gone. No history append: this
/// continues the original attempt rather than logging a new one.
#[tauri::command]
pub(crate) async fn relabel_transcription(
    path: String,
    segments: Vec<whisper::WhisperSegment>,
    audio_secs: f32,
) -> Result<FileTranscriptionResult, String> {
    if segments.is_empty() {
        return Err("nothing to label — transcribe first".to_string());
    }
    if !std::path::Path::new(&path).exists() {
        return Err("audio file is gone — remove the item and re-add it".to_string());
    }
    let t0 = Instant::now();
    let speakers = tokio::task::spawn_blocking(move || {
        nemotron::diarize_file(std::path::Path::new(&path), audio_secs)
    })
    .await
    .map_err(|e| format!("labeling task failed: {e}"))?
    .map_err(|e| e.to_string())?;
    let transcript = nemotron::apply_speaker_labels(&segments, &speakers);
    let latency_ms = t0.elapsed().as_millis() as u64;
    Ok(FileTranscriptionResult {
        chars: transcript.chars().count(),
        transcript,
        audio_secs,
        latency_ms,
        segments,
        label_error: None,
    })
}
