use crate::nemotron;
use crate::whisper;
use crate::AppState;
use serde::Serialize;
use std::sync::Arc;
use std::time::Instant;
use tauri::{Emitter, State};
/// Lists allow-listed Whisper models with download status.
#[tauri::command]
pub(crate) fn list_whisper_models() -> Vec<whisper::WhisperModelInfo> {
    whisper::list_available_models()
}

/// What the provider's own catalog says right now.
#[derive(Debug, Serialize)]
pub(crate) struct CloudSttModelList {
    models: Vec<whisper::CloudSttModel>,
    /// Why discovery failed, when it did. A missing key is not an error.
    error: Option<String>,
}

/// Asks the provider which speech-to-text models the saved key can use, and
/// widens the runtime allow-list so those models transcribe immediately.
/// Errors come back as data: the page falls back to the curated catalog and
/// shows a quiet note instead of an error state.
#[tauri::command]
pub(crate) async fn list_cloud_stt_models(provider: String) -> CloudSttModelList {
    let Some(key) = crate::provider_keys::get_provider_key(&provider) else {
        return CloudSttModelList {
            models: Vec::new(),
            error: None,
        };
    };
    match whisper::discover_cloud_stt_models(&provider, &key).await {
        Ok(models) => {
            whisper::remember_discovered_models(models.iter().map(|model| model.id.clone()));
            CloudSttModelList {
                models,
                error: None,
            }
        }
        Err(error) => CloudSttModelList {
            models: Vec::new(),
            error: Some(error),
        },
    }
}

/// Downloads a Whisper model from HF with progress events.
/// Emits `whisper:download-progress` with `{file, downloaded, total}`.
#[tauri::command]
pub(crate) async fn download_whisper_model(
    window: tauri::Window,
    file: String,
) -> Result<(), String> {
    use futures_util::StreamExt;
    use std::io::Write;

    if !whisper::is_allowed_model(&file) {
        return Err(format!("Model not in allow-list: {file}"));
    }

    // Resolve HF URL — distil models live in a different repo with a different filename
    let (repo, hf_file) = if file == "ggml-distil-small.en.bin" {
        ("distil-whisper/distil-small.en", "ggml-small-32-2.en.bin")
    } else if file == "ggml-distil-medium.en.bin" {
        ("distil-whisper/distil-medium.en", "ggml-medium-32-2.en.bin")
    } else {
        ("ggerganov/whisper.cpp", file.as_str())
    };

    // Only allow HF hosts (SEC-001)
    let url = format!("https://huggingface.co/{repo}/resolve/main/{hf_file}");
    if !url.starts_with("https://huggingface.co/") {
        return Err("Invalid download URL".into());
    }

    let dest = whisper::find_whisper_model_path_for_file(&file);
    // First-ever download: the resolved `models/` dir may not exist yet.
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("bin.tmp");

    let client = reqwest::Client::new();
    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);

    let mut file_out =
        std::fs::File::create(&tmp).map_err(|e| format!("Failed to create tmp file: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        file_out.write_all(&chunk).map_err(|e| e.to_string())?;
        downloaded += chunk.len() as u64;
        let _ = window.emit(
            "whisper:download-progress",
            serde_json::json!({ "file": file, "downloaded": downloaded, "total": total }),
        );
    }
    drop(file_out);
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&tmp, &dest).map_err(|e| format!("Failed to move file into place: {e}"))?;
    let _ = window.emit(
        "whisper:download-progress",
        serde_json::json!({ "file": file, "downloaded": downloaded, "total": total }),
    );
    Ok(())
}

/// Outcome of the Models-page local model check.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct LocalModelTestResult {
    /// What the selected model heard in the bundled probe clip.
    pub transcript: String,
    pub latency_ms: u64,
}

/// Transcribes the bundled probe clip with the selected local model, so users
/// can confirm the on-device weights work before relying on them. Uses the same
/// GPU verdict, preprocessing, and provider path as real transcriptions.
#[tauri::command]
pub(crate) async fn test_local_model(
    state: State<'_, Arc<AppState>>,
    file: String,
) -> Result<LocalModelTestResult, String> {
    if !whisper::is_allowed_model(&file) {
        return Err(format!("Model not in allow-list: {file}"));
    }
    // The GPU verdict is behind a lock on borrowed state; copy it before the
    // blocking closure, which requires 'static values.
    let use_gpu = state.local_gpu_allowed();
    tokio::task::spawn_blocking(move || {
        let samples = whisper::probe_samples().map_err(|e| e.to_string())?;
        let provider = whisper::provider_for("local", &file, use_gpu).map_err(|e| e.to_string())?;
        let started = Instant::now();
        let transcript = provider
            .transcribe(&samples, None, None)
            .map_err(|e| e.to_string())?;
        Ok(LocalModelTestResult {
            transcript: transcript.trim().to_string(),
            latency_ms: started.elapsed().as_millis() as u64,
        })
    })
    .await
    .map_err(|e| format!("model test task failed: {e}"))?
}

/// Whether the diarization GGUF is already on disk (drives the Models-page
/// toggle + download button state).
#[tauri::command]
pub(crate) fn diarization_model_status() -> bool {
    nemotron::find_nemo_model_path().exists()
}

/// Downloads the diarization GGUF weights from Hugging Face with progress
/// events and SHA-256 verification against the pinned digest below.
/// Emits `whisper:download-progress` with `{file, downloaded, total}` keyed
/// by the GGUF filename. Fixed file + host (no parameters) so there is no
/// allow-list bypass surface. Idempotent: re-downloads overwrite.
#[tauri::command]
pub(crate) async fn download_diarization_model(window: tauri::Window) -> Result<(), String> {
    use futures_util::StreamExt;
    use sha2::{Digest, Sha256};
    use std::io::Write;

    // Pinned 2026-09-24: `Nemotron-3-Diarization.q8_0.gguf` (107,012,128 bytes).
    const URL: &str = "https://huggingface.co/nvidia/Nemotron-3-Diarization/resolve/main/Nemotron-3-Diarization.q8_0.gguf";
    const EXPECTED_SHA256: &str =
        "08456d9e22cd9a323c0364d98375f3746d6e68507ebb705cd46438c534c7a3a1";
    const FILE: &str = nemotron::NEMO_MODEL_FILE;

    if !URL.starts_with("https://huggingface.co/") {
        return Err("Invalid download URL".into());
    }

    let dest = nemotron::find_nemo_model_path();
    // First-ever download: the resolved `models/` dir may not exist yet.
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("gguf.tmp");

    let client = reqwest::Client::new();
    let resp = client.get(URL).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);

    let mut file_out =
        std::fs::File::create(&tmp).map_err(|e| format!("Failed to create tmp file: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        file_out.write_all(&chunk).map_err(|e| e.to_string())?;
        downloaded += chunk.len() as u64;
        let _ = window.emit(
            "whisper:download-progress",
            serde_json::json!({ "file": FILE, "downloaded": downloaded, "total": total }),
        );
    }
    drop(file_out);

    let bytes = std::fs::read(&tmp).map_err(|e| format!("Failed to re-read tmp file: {e}"))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = format!("{:x}", hasher.finalize());
    if digest != EXPECTED_SHA256 {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "Download verification failed: SHA-256 mismatch (got {digest}) — deleted, try again"
        ));
    }
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&tmp, &dest).map_err(|e| format!("Failed to move file into place: {e}"))?;
    let _ = window.emit(
        "whisper:download-progress",
        serde_json::json!({ "file": FILE, "downloaded": downloaded, "total": total }),
    );
    Ok(())
}
