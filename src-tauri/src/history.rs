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
    /// Origin: `file`, `url`, `record`, `dictation`, or `meeting`. Empty for
    /// entries written before this field existed.
    #[serde(default)]
    pub source: String,
    /// Number of meeting channels (0 for non-meeting entries).
    #[serde(default)]
    pub channel_count: usize,
    /// Distinct speakers in a meeting (0 for non-meeting entries).
    #[serde(default)]
    pub speaker_count: usize,
    /// Per-meeting consent acknowledgement. False for non-meeting entries and
    /// for entries written before this field existed.
    #[serde(default)]
    pub consent_ack: bool,
    /// Recording file ID under `recordings/`, absent when audio was not kept
    /// or the entry predates retained audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording_id: Option<String>,
}

fn path() -> Result<PathBuf> {
    Ok(crate::platform::data_dir()?.join("history.json"))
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
    append_to_with(&path, entry, crate::recordings::remove_if_present)
}

fn append_to_with<F>(path: &Path, entry: HistoryEntry, mut delete_recording: F) -> Result<()>
where
    F: FnMut(&str) -> Result<()>,
{
    let mut entries = load_from(path);
    entries.push(entry);
    let mut pruned = Vec::new();
    if entries.len() > MAX_HISTORY_ENTRIES {
        let excess = entries.len() - MAX_HISTORY_ENTRIES;
        pruned = entries.drain(0..excess).collect();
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

    for dropped in pruned {
        let Some(recording_id) = dropped.recording_id.as_deref() else {
            continue;
        };
        if let Err(error) = delete_recording(recording_id) {
            eprintln!("history: failed to delete pruned recording {recording_id}: {error:#}");
        }
    }
    Ok(())
}

/// Clears all entries and deletes recordings attached to them.
pub fn clear() -> Result<()> {
    let path = path()?;
    clear_with(&path, crate::recordings::remove_if_present)
}

fn clear_with<F>(path: &Path, mut delete_recording: F) -> Result<()>
where
    F: FnMut(&str) -> Result<()>,
{
    let entries = load_from(path);
    for recording_id in entries
        .iter()
        .filter_map(|entry| entry.recording_id.as_deref())
    {
        delete_recording(recording_id)
            .with_context(|| format!("failed to delete recording {recording_id}"))?;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("failed to create history dir")?;
    }
    std::fs::write(path, "[]").context("failed to clear history.json")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::test_support::temp_dir;
    use crate::recordings::remove_if_present_in;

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
            source: "dictation".into(),
            channel_count: 0,
            speaker_count: 0,
            consent_ack: false,
            recording_id: None,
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
            append_to_with(&path, sample(i), |_| Ok(())).unwrap();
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

    #[test]
    fn legacy_json_should_load_with_empty_meeting_fields() {
        let json = r#"[{"at_unix_ms":1,"provider":"local","model":"ggml-base.en.bin",
            "audio_secs":2.5,"latency_ms":3200,"chars":12,"transcript":"hi","ok":true}]"#;

        let entries: Vec<HistoryEntry> = serde_json::from_str(json).unwrap();

        assert_eq!(entries[0].source, "");
        assert_eq!(entries[0].channel_count, 0);
        assert_eq!(entries[0].speaker_count, 0);
        assert!(!entries[0].consent_ack);
        assert_eq!(entries[0].recording_id, None);
    }

    #[test]
    fn recording_id_should_round_trip_and_be_omitted_when_absent() {
        let mut entry = sample(1);
        assert!(!serde_json::to_string(&entry)
            .unwrap()
            .contains("recording_id"));

        entry.recording_id = Some("meeting-1-0".into());
        let json = serde_json::to_string(&entry).unwrap();
        let loaded: HistoryEntry = serde_json::from_str(&json).unwrap();

        assert_eq!(loaded.recording_id.as_deref(), Some("meeting-1-0"));
    }

    #[test]
    fn consent_ack_should_round_trip_through_json() {
        let mut entry = sample(1);
        entry.consent_ack = true;

        let json = serde_json::to_string(&entry).unwrap();
        let loaded: HistoryEntry = serde_json::from_str(&json).unwrap();

        assert!(loaded.consent_ack);
    }

    #[test]
    fn clear_should_delete_attached_meeting_and_record_audio_and_keep_unattached() {
        let path = temp_path("clear-recordings");
        let rec_dir = temp_dir("history", "clear-recordings");
        std::fs::create_dir_all(&rec_dir).unwrap();
        for name in [
            "meeting-attached.wav",
            "meeting-unattached.wav",
            "record-attached.wav",
            "record-unattached.wav",
        ] {
            std::fs::write(rec_dir.join(name), b"audio").unwrap();
        }
        let mut meeting_attached = sample(1);
        meeting_attached.recording_id = Some("meeting-attached".into());
        let mut meeting_missing = sample(2);
        meeting_missing.recording_id = Some("meeting-missing".into());
        let mut meeting_invalid = sample(3);
        meeting_invalid.recording_id = Some("../escape".into());
        let mut record_attached = sample(4);
        record_attached.recording_id = Some("record-attached".into());
        let mut record_missing = sample(5);
        record_missing.recording_id = Some("record-missing".into());
        let mut record_invalid = sample(6);
        record_invalid.recording_id = Some("record-../escape".into());
        std::fs::write(
            &path,
            serde_json::to_string(&[
                meeting_attached,
                meeting_missing,
                meeting_invalid,
                record_attached,
                record_missing,
                record_invalid,
            ])
            .unwrap(),
        )
        .unwrap();

        clear_with(&path, |id| remove_if_present_in(&rec_dir, id)).unwrap();

        assert!(load_from(&path).is_empty());
        assert!(!rec_dir.join("meeting-attached.wav").exists());
        assert!(rec_dir.join("meeting-unattached.wav").exists());
        assert!(!rec_dir.join("record-attached.wav").exists());
        assert!(rec_dir.join("record-unattached.wav").exists());
        let _ = std::fs::remove_dir_all(&rec_dir);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn clear_should_not_replace_history_when_recording_delete_fails() {
        let path = temp_path("clear-failure");
        let mut entry = sample(1);
        entry.recording_id = Some("meeting-attached".into());
        std::fs::write(&path, serde_json::to_string(&[entry]).unwrap()).unwrap();

        let error = clear_with(&path, |_| anyhow::bail!("permission denied")).unwrap_err();

        assert!(error.to_string().contains("failed to delete recording"));
        assert_eq!(load_from(&path).len(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn append_pruning_should_delete_only_pruned_meeting_and_record_audio() {
        let path = temp_path("prune-recordings");
        let rec_dir = temp_dir("history", "prune-recordings");
        std::fs::create_dir_all(&rec_dir).unwrap();
        for name in [
            "meeting-dropped.wav",
            "meeting-kept.wav",
            "meeting-unattached.wav",
            "record-dropped.wav",
            "record-kept.wav",
            "record-unattached.wav",
        ] {
            std::fs::write(rec_dir.join(name), b"audio").unwrap();
        }
        let mut initial: Vec<HistoryEntry> = (0..MAX_HISTORY_ENTRIES as i64).map(sample).collect();
        initial[0].recording_id = Some("record-dropped".into());
        initial[1].recording_id = Some("record-missing".into());
        initial[2].recording_id = Some("record-../escape".into());
        initial[3].recording_id = Some("meeting-dropped".into());
        initial[4].recording_id = Some("meeting-kept".into());
        initial[5].recording_id = Some("record-kept".into());
        std::fs::write(&path, serde_json::to_string(&initial).unwrap()).unwrap();

        for timestamp in 1_000..1_004 {
            append_to_with(&path, sample(timestamp), |id| {
                remove_if_present_in(&rec_dir, id)
            })
            .unwrap();
        }

        assert!(!rec_dir.join("record-dropped.wav").exists());
        assert!(!rec_dir.join("meeting-dropped.wav").exists());
        assert!(rec_dir.join("record-kept.wav").exists());
        assert!(rec_dir.join("meeting-kept.wav").exists());
        assert!(rec_dir.join("record-unattached.wav").exists());
        assert!(rec_dir.join("meeting-unattached.wav").exists());
        assert_eq!(load_from(&path)[0].at_unix_ms, 4);
        let _ = std::fs::remove_dir_all(&rec_dir);
        let _ = std::fs::remove_file(&path);
    }
}
