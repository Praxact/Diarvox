//! Local utterance history for the dashboard (Phase 2).
//!
//! Append-only JSON log beside `settings.json`, capped at [`MAX_HISTORY_ENTRIES`]
//! with oldest-first pruning. Writes are atomic (temp file + swap) so killing
//! the daemon mid-utterance can't corrupt the log. All I/O failures are
//! returned — callers in the hot path must ignore them: history must never
//! break dictation.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Max retained entries; oldest pruned on append.
pub const MAX_HISTORY_ENTRIES: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub at_unix_ms: i64,
    pub provider: String,
    pub model: String,
    pub audio_secs: f32,
    pub latency_ms: u64,
    pub chars: usize,
    pub transcript: String,
    pub ok: bool,
}

fn path() -> Result<PathBuf> {
    let base = std::env::var("APPDATA").context("APPDATA not set")?;
    Ok(PathBuf::from(base)
        .join("LocalDictation")
        .join("history.json"))
}

/// Loads all entries; missing or corrupt files load as empty (never errors).
pub fn load() -> Vec<HistoryEntry> {
    load_from(&path().unwrap_or_else(|_| PathBuf::from("history.json")))
}

fn load_from(path: &Path) -> Vec<HistoryEntry> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// Appends one entry, pruning oldest beyond the cap. Atomic swap like settings.
pub fn append(entry: HistoryEntry) -> Result<()> {
    let path = path()?;
    append_to(&path, entry)
}

fn append_to(path: &Path, entry: HistoryEntry) -> Result<()> {
    let mut entries = load_from(path);
    entries.push(entry);
    if entries.len() > MAX_HISTORY_ENTRIES {
        entries.drain(0..entries.len() - MAX_HISTORY_ENTRIES);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("failed to create history dir")?;
    }
    let json = serde_json::to_string_pretty(&entries).context("failed to serialize history")?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).context("failed to write history.tmp")?;
    // Windows `rename` won't overwrite an existing file, so remove first.
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path).context("failed to swap history.json into place")?;
    Ok(())
}

/// Clears all entries (dashboard Clear-all).
pub fn clear() -> Result<()> {
    let path = path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("failed to create history dir")?;
    }
    std::fs::write(&path, "[]").context("failed to clear history.json")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(i: i64) -> HistoryEntry {
        HistoryEntry {
            at_unix_ms: i,
            provider: "local".into(),
            model: "ggml-base.en.bin".into(),
            audio_secs: 2.5,
            latency_ms: 3200,
            chars: 12,
            transcript: format!("utterance {i}"),
            ok: true,
        }
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "transcribe_history_test_{}_{}.json",
            std::process::id(),
            name
        ))
    }

    #[test]
    fn append_should_keep_newest_100() {
        let path = temp_path("cap");
        let _ = std::fs::remove_file(&path);
        for i in 0..105 {
            append_to(&path, sample(i)).unwrap();
        }
        let entries = load_from(&path);
        assert_eq!(entries.len(), 100);
        assert_eq!(entries[0].at_unix_ms, 5);
        assert_eq!(entries[99].at_unix_ms, 104);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn load_from_should_return_empty_for_missing_or_corrupt_file() {
        let missing = temp_path("missing-xyz");
        let _ = std::fs::remove_file(&missing);
        assert!(load_from(&missing).is_empty());
        let corrupt = temp_path("corrupt");
        std::fs::write(&corrupt, "{not json").unwrap();
        assert!(load_from(&corrupt).is_empty());
        let _ = std::fs::remove_file(&corrupt);
    }
}
