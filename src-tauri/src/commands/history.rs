use crate::history;
use crate::history::HistoryEntry;
/// Utterance history, newest first, for the dashboard.
#[tauri::command]
pub(crate) fn list_history() -> Vec<HistoryEntry> {
    let mut entries = history::load();
    entries.sort_by_key(|e| std::cmp::Reverse(e.at_unix_ms));
    entries
}

/// Clears the utterance history file.
#[tauri::command]
pub(crate) fn clear_history() -> Result<(), String> {
    history::clear().map_err(|e| e.to_string())
}
