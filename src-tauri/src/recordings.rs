//! Retained audio recordings stored beside `history.json`.
//!
//! Each kept meeting becomes one playable 16 kHz, 16-bit stereo PCM WAV under
//! `<data_dir>/recordings/`: system audio on the left channel, microphone on
//! the right. Opted-in Workspace Record clips become 16 kHz, 16-bit mono PCM
//! WAVs in the same directory. Transcripts reference each file by recording
//! ID; history JSON never embeds audio.

use anyhow::{bail, Context, Result};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::meeting::SAMPLE_RATE;
use crate::temp_guard::remove_on_drop;

const RECORDINGS_DIR: &str = "recordings";
const MAX_ID_LEN: usize = 80;
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// Metadata for a recording saved on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SavedRecording {
    pub id: String,
    pub path: String,
    pub size_bytes: u64,
}

/// Resolves the recordings directory under the app's per-user data directory.
pub(crate) fn dir() -> Result<PathBuf> {
    Ok(crate::platform::data_dir()?.join(RECORDINGS_DIR))
}

/// Generates a unique, path-safe recording ID for this process.
fn new_id(prefix: &str) -> String {
    let sequence = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{sequence}", crate::now_unix_ms())
}

fn new_meeting_id() -> String {
    new_id("meeting")
}

fn new_record_id() -> String {
    new_id("record")
}

fn path_for_id_in(dir: &Path, id: &str) -> Result<PathBuf> {
    validate_id(id)?;
    Ok(dir.join(format!("{id}.wav")))
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn validate_id(id: &str) -> Result<()> {
    if !is_valid_id(id) {
        bail!("invalid recording id");
    }
    Ok(())
}

/// Resolves an existing retained recording under the app's recordings directory.
pub(crate) fn existing_path(id: &str) -> Result<PathBuf> {
    existing_path_in(&dir()?, id)
}

fn existing_path_in(dir: &Path, id: &str) -> Result<PathBuf> {
    let path = path_for_id_in(dir, id)?;
    if !path.is_file() {
        bail!("recording not found");
    }
    Ok(path)
}

/// Deletes a retained recording if it exists. Invalid IDs and missing files are
/// ignored so stale history entries can never block cleanup.
pub(crate) fn remove_if_present(id: &str) -> Result<()> {
    remove_if_present_in(&dir()?, id)
}

pub(crate) fn remove_if_present_in(dir: &Path, id: &str) -> Result<()> {
    if !is_valid_id(id) {
        return Ok(());
    }
    let path = dir.join(format!("{id}.wav"));
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            Err(error).with_context(|| format!("failed to delete recording: {}", path.display()))
        }
    }
}

/// Saves system (left) and mic (right) samples as a new WAV.
pub(crate) fn save_meeting_wav(system: &[f32], mic: &[f32]) -> Result<SavedRecording> {
    let dir = dir()?;
    save_meeting_wav_in(&dir, &new_meeting_id(), system, mic)
}

fn save_meeting_wav_in(
    dir: &Path,
    id: &str,
    system: &[f32],
    mic: &[f32],
) -> Result<SavedRecording> {
    let target = path_for_id_in(dir, id)?;
    std::fs::create_dir_all(dir)
        .with_context(|| format!("failed to create recordings directory: {}", dir.display()))?;
    if target.exists() {
        bail!("recording already exists: {}", target.display());
    }

    let temp = dir.join(format!("{id}.wav.tmp"));
    let _temp_guard = remove_on_drop(temp.clone());
    let spec = WavSpec {
        channels: 2,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(&temp, spec)
        .with_context(|| format!("failed to create recording: {}", temp.display()))?;
    for index in 0..system.len().max(mic.len()) {
        let system_sample = system.get(index).copied().unwrap_or(0.0);
        let mic_sample = mic.get(index).copied().unwrap_or(0.0);
        writer
            .write_sample(to_i16(system_sample))
            .context("failed to write recording sample")?;
        writer
            .write_sample(to_i16(mic_sample))
            .context("failed to write recording sample")?;
    }
    writer
        .finalize()
        .with_context(|| format!("failed to finalize recording: {}", temp.display()))?;
    std::fs::rename(&temp, &target)
        .with_context(|| format!("failed to publish recording: {}", target.display()))?;

    let size_bytes = std::fs::metadata(&target)
        .with_context(|| format!("failed to inspect recording: {}", target.display()))?
        .len();
    let path = target
        .to_str()
        .context("recording path is not valid UTF-8")?
        .to_string();
    Ok(SavedRecording {
        id: id.to_string(),
        path,
        size_bytes,
    })
}

/// Saves decoded 16k mono samples from the Workspace Record tab as a new WAV.
pub(crate) fn save_record_wav(samples: &[f32]) -> Result<SavedRecording> {
    let dir = dir()?;
    save_record_wav_in(&dir, &new_record_id(), samples)
}

fn save_record_wav_in(dir: &Path, id: &str, samples: &[f32]) -> Result<SavedRecording> {
    let target = path_for_id_in(dir, id)?;
    std::fs::create_dir_all(dir)
        .with_context(|| format!("failed to create recordings directory: {}", dir.display()))?;
    if target.exists() {
        bail!("recording already exists: {}", target.display());
    }

    let temp = dir.join(format!("{id}.wav.tmp"));
    let _temp_guard = remove_on_drop(temp.clone());
    let spec = WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(&temp, spec)
        .with_context(|| format!("failed to create recording: {}", temp.display()))?;
    for sample in samples {
        writer
            .write_sample(to_i16(*sample))
            .context("failed to write recording sample")?;
    }
    writer
        .finalize()
        .with_context(|| format!("failed to finalize recording: {}", temp.display()))?;
    std::fs::rename(&temp, &target)
        .with_context(|| format!("failed to publish recording: {}", target.display()))?;

    let size_bytes = std::fs::metadata(&target)
        .with_context(|| format!("failed to inspect recording: {}", target.display()))?
        .len();
    let path = target
        .to_str()
        .context("recording path is not valid UTF-8")?
        .to_string();
    Ok(SavedRecording {
        id: id.to_string(),
        path,
        size_bytes,
    })
}

fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::test_support::temp_dir;

    #[test]
    fn save_should_write_stereo_wav_with_system_left_mic_right_and_padding() {
        let dir = temp_dir("recordings", "stereo");
        let result = save_meeting_wav_in(&dir, "meeting-test-1", &[0.0, 0.5], &[1.0]).unwrap();

        let path = dir.join("meeting-test-1.wav");
        assert_eq!(result.path, path.to_str().unwrap());
        assert_eq!(result.size_bytes, std::fs::metadata(&path).unwrap().len());
        assert!(!dir.join("meeting-test-1.wav.tmp").exists());

        let mut reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.channels, 2);
        assert_eq!(spec.sample_rate, 16_000);
        assert_eq!(spec.bits_per_sample, 16);
        assert_eq!(spec.sample_format, SampleFormat::Int);
        let samples: Vec<i16> = reader.samples::<i16>().map(Result::unwrap).collect();
        assert_eq!(samples, vec![0, 32_767, 16_384, 0]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_should_refuse_to_overwrite_an_existing_recording() {
        let dir = temp_dir("recordings", "existing");
        std::fs::create_dir_all(&dir).unwrap();
        let target = path_for_id_in(&dir, "meeting-existing").unwrap();
        std::fs::write(&target, b"keep").unwrap();

        let error = save_meeting_wav_in(&dir, "meeting-existing", &[0.1], &[0.1]).unwrap_err();

        assert!(error.to_string().contains("already exists"));
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
        assert!(!dir.join("meeting-existing.wav.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_for_id_should_reject_unsafe_ids_and_confine_safe_ids() {
        let dir = temp_dir("recordings", "ids");
        for id in [
            "",
            "../escape",
            "meeting/escape",
            "meeting\\escape",
            "meeting.wav",
            "meeting space",
        ] {
            assert!(path_for_id_in(&dir, id).is_err(), "accepted {id:?}");
        }
        assert!(path_for_id_in(&dir, &"a".repeat(MAX_ID_LEN + 1)).is_err());

        let resolved = path_for_id_in(&dir, "meeting_valid-1").unwrap();
        assert_eq!(resolved.parent(), Some(dir.as_path()));
        assert_eq!(resolved.file_name().unwrap(), "meeting_valid-1.wav");
    }

    #[test]
    fn save_record_wav_in_should_write_mono_wav() {
        let dir = temp_dir("recordings", "record-mono");
        let result = save_record_wav_in(&dir, "record-test-1", &[0.0, 0.5, -1.0, 1.0]).unwrap();

        let path = dir.join("record-test-1.wav");
        assert_eq!(result.path, path.to_str().unwrap());
        assert_eq!(result.size_bytes, std::fs::metadata(&path).unwrap().len());
        assert!(!dir.join("record-test-1.wav.tmp").exists());

        let mut reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.sample_rate, 16_000);
        assert_eq!(spec.bits_per_sample, 16);
        assert_eq!(spec.sample_format, SampleFormat::Int);
        let samples: Vec<i16> = reader.samples::<i16>().map(Result::unwrap).collect();
        assert_eq!(samples, vec![0, 16_384, -32_767, 32_767]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_record_wav_in_should_refuse_to_overwrite_an_existing_recording() {
        let dir = temp_dir("recordings", "record-existing");
        std::fs::create_dir_all(&dir).unwrap();
        let target = path_for_id_in(&dir, "record-existing").unwrap();
        std::fs::write(&target, b"keep").unwrap();

        let error = save_record_wav_in(&dir, "record-existing", &[0.1]).unwrap_err();

        assert!(error.to_string().contains("already exists"));
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
        assert!(!dir.join("record-existing.wav.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn generated_ids_should_be_unique_safe_and_prefixed() {
        let first = new_record_id();
        let second = new_record_id();
        let meeting = new_meeting_id();

        assert_ne!(first, second);
        assert!(first.starts_with("record-"));
        assert!(second.starts_with("record-"));
        assert!(meeting.starts_with("meeting-"));
        assert!(validate_id(&first).is_ok());
        assert!(validate_id(&second).is_ok());
        assert!(validate_id(&meeting).is_ok());
    }

    #[test]
    fn existing_path_should_return_only_existing_recording() {
        let dir = temp_dir("recordings", "existing");
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("meeting-found.wav");
        std::fs::write(&target, b"audio").unwrap();

        assert_eq!(existing_path_in(&dir, "meeting-found").unwrap(), target);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_path_should_reject_missing_and_invalid_ids() {
        let dir = temp_dir("recordings", "lookup-reject");
        std::fs::create_dir_all(&dir).unwrap();

        assert!(existing_path_in(&dir, "meeting-missing").is_err());
        for id in ["", "../escape", "meeting/escape", "meeting.wav"] {
            assert!(existing_path_in(&dir, id).is_err(), "accepted {id:?}");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_if_present_should_delete_existing_recording() {
        let dir = temp_dir("recordings", "remove");
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("meeting-remove.wav");
        std::fs::write(&target, b"audio").unwrap();

        remove_if_present_in(&dir, "meeting-remove").unwrap();

        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_if_present_should_ignore_missing_and_invalid_ids() {
        let dir = temp_dir("recordings", "remove-ignore");
        std::fs::create_dir_all(&dir).unwrap();
        let unattached = dir.join("meeting-unattached.wav");
        std::fs::write(&unattached, b"audio").unwrap();

        remove_if_present_in(&dir, "meeting-missing").unwrap();
        remove_if_present_in(&dir, "../escape").unwrap();

        assert!(unattached.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
