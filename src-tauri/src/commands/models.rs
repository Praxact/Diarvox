use crate::nemotron;
use crate::whisper;
use crate::AppState;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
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
    let key = {
        let provider = provider.clone();
        crate::commands::keys::run_keyring(move || {
            crate::provider_keys::get_provider_key(&provider)
        })
        .await
    };
    let key = match key {
        Ok(Some(key)) => key,
        Ok(None) => {
            return CloudSttModelList {
                models: Vec::new(),
                error: None,
            }
        }
        Err(error) => {
            return CloudSttModelList {
                models: Vec::new(),
                error: Some(error),
            }
        }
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
    // Block deletion for the whole download, including the final rename.
    let _lease = whisper::lease_model(&file);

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

    // Downloads always target the writable models dir: installed resources are
    // read-only in AppImage and root-owned under `/usr/lib/Diarvox` in the .deb.
    let dest = whisper::models_dir().join(&file);
    // First-ever download: the writable `models/` dir may not exist yet.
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

/// Deletes a downloaded Whisper model from the writable models directory.
/// Bundled copies are never writable and are never touched.
#[tauri::command]
pub(crate) fn delete_whisper_model(file: String) -> Result<(), String> {
    if !whisper::is_allowed_model(&file) {
        return Err(format!("Model not in allow-list: {file}"));
    }
    whisper::delete_model_file(&file)
}

/// Outcome of the Models-page local model check.
#[derive(Debug, Serialize)]
pub(crate) struct LocalModelTestResult {
    /// What the selected model heard in the bundled probe clip.
    pub transcript: String,
    /// True when the transcript resembles the probe's known-good reference.
    /// Advisory: a mismatch still returns the transcript for the user to judge.
    pub matches_reference: bool,
    pub latency_ms: u64,
}

/// Holds the in-flight test slot; dropping it clears the flag on success and
/// on error, including a panic inside the blocking task.
struct ModelTestSlot<'a>(&'a AtomicBool);

impl Drop for ModelTestSlot<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Claims the single test slot, or explains why the caller must wait.
fn claim_model_test(running: &AtomicBool) -> Result<ModelTestSlot<'_>, String> {
    running
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .map(|_| ModelTestSlot(running))
        .map_err(|_| "A model test is already running — wait for it to finish.".to_string())
}

/// Transcribes the bundled probe clip with the selected local model, so users
/// can confirm the on-device weights work before relying on them. Uses the same
/// GPU verdict, preprocessing, and provider path as real transcriptions.
///
/// The probe deliberately passes `None` for language and prompt so the fixed
/// reference transcript stays a stable comparison; production passes the user's
/// initial prompt. The reference match is advisory — a mismatch still returns
/// the transcript for the user to judge.
#[tauri::command]
pub(crate) async fn test_local_model(
    state: State<'_, Arc<AppState>>,
    file: String,
) -> Result<LocalModelTestResult, String> {
    if !whisper::is_allowed_model(&file) {
        return Err(format!("Model not in allow-list: {file}"));
    }
    let _slot = claim_model_test(&state.model_test_running)?;
    // The GPU verdict is behind a lock on borrowed state; copy it before the
    // blocking closure, which requires 'static values.
    let use_gpu = state.local_gpu_allowed();
    tokio::task::spawn_blocking(move || {
        // Diagnostic probe: fixed bundled clip; bypass the speech gate.
        let samples = whisper::probe_samples().map_err(|e| e.to_string())?;
        let provider = whisper::provider_for("local", &file, use_gpu).map_err(|e| e.to_string())?;
        let started = Instant::now();
        let transcript = provider
            .transcribe(&samples, None, None)
            .map_err(|e| e.to_string())?;
        let transcript = transcript.trim().to_string();
        let matches_reference = whisper::probe_text_matches(&transcript);
        Ok(LocalModelTestResult {
            transcript,
            matches_reference,
            latency_ms: started.elapsed().as_millis() as u64,
        })
    })
    .await
    .map_err(|e| format!("model test task failed: {e}"))?
}

/// Whether this build has a native diarization sidecar. Targets without one
/// show the feature as unavailable instead of offering a download that cannot
/// succeed.
#[tauri::command]
pub(crate) fn diarization_supported() -> bool {
    nemotron::diarization_supported()
}

/// Whether the diarization GGUF is already on disk (drives the Models-page
/// toggle + download button state).
#[tauri::command]
pub(crate) fn diarization_model_status() -> bool {
    nemotron::diarization_supported() && nemotron::find_nemo_model_path().exists()
}

/// Whether the active provider/model can produce speaker labels, plus the
/// user-facing reason when it cannot. The frontend uses this to keep label
/// controls visible but disabled instead of hiding them.
#[tauri::command]
pub(crate) fn speaker_label_availability(
    provider: String,
    model: String,
) -> nemotron::SpeakerLabelAvailability {
    nemotron::speaker_label_availability(&provider, &model)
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

    if !nemotron::diarization_supported() {
        return Err(nemotron::UNSUPPORTED_PLATFORM_ERROR.into());
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_test_result_should_serialize_snake_case_to_match_the_frontend() {
        let result = LocalModelTestResult {
            transcript: "Hello this is a test of the dictation pipeline.".into(),
            matches_reference: true,
            latency_ms: 1234,
        };

        let json = serde_json::to_string(&result).expect("serializes");

        assert!(json.contains("\"matches_reference\":true"), "got: {json}");
        assert!(json.contains("\"latency_ms\":1234"), "got: {json}");
        assert!(!json.contains("matchesReference"), "got: {json}");
        assert!(!json.contains("latencyMs"), "got: {json}");
    }

    #[test]
    fn claim_model_test_should_reject_a_second_concurrent_run() {
        let running = AtomicBool::new(false);
        let slot = claim_model_test(&running).expect("first claim succeeds");

        let Err(message) = claim_model_test(&running) else {
            panic!("second claim must be rejected");
        };
        assert!(message.contains("already running"), "got: {message}");

        drop(slot);
        assert!(
            claim_model_test(&running).is_ok(),
            "slot must be reusable after drop"
        );
    }
}
