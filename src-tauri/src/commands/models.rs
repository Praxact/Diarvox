use tauri::Emitter;
use crate::whisper;
/// Lists allow-listed Whisper models with download status.
#[tauri::command]
pub(crate) fn list_whisper_models() -> Vec<whisper::WhisperModelInfo> {
    whisper::list_available_models()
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
    // Ensure models/ dir exists — walk up from dest to find repo root, or use dest's parent
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("bin.tmp");

    let client = reqwest::Client::new();
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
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
    std::fs::rename(&tmp, &dest)
        .map_err(|e| format!("Failed to move file into place: {e}"))?;
    let _ = window.emit(
        "whisper:download-progress",
        serde_json::json!({ "file": file, "downloaded": downloaded, "total": total }),
    );
    Ok(())
}
