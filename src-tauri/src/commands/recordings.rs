use crate::recordings;

/// Resolves a retained recording ID to an existing WAV path for History playback.
#[tauri::command]
pub(crate) fn recording_path(recording_id: String) -> Result<String, String> {
    let path = recordings::existing_path(&recording_id).map_err(|error| error.to_string())?;
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| "recording path is not valid UTF-8".to_string())
}
