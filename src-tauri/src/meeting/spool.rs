//! Per-channel PCM spooling.
//!
//! Meeting audio is written to disk as it is captured so a multi-hour call
//! never lives in RAM (REQ-005). Spools are 16 kHz mono `i16` little-endian,
//! the same shape the transcription pipeline already consumes.

use anyhow::{Context, Result};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use super::SAMPLE_RATE;

const BYTES_PER_SAMPLE: u64 = 2;

/// Default cap: four hours per channel (~460 MB). Meetings longer than this
/// stop spooling rather than filling the disk.
pub(crate) const MAX_SPOOL_SECS: u64 = 4 * 60 * 60;
pub(crate) const MAX_SPOOL_BYTES: u64 = MAX_SPOOL_SECS * SAMPLE_RATE as u64 * BYTES_PER_SAMPLE;

/// An append-only 16 kHz mono `i16` file for one channel.
pub(crate) struct Spool {
    path: PathBuf,
    writer: BufWriter<File>,
    max_bytes: u64,
    bytes_written: u64,
}

impl Spool {
    /// Creates (or truncates) `<dir>/<name>.pcm` with the default 4-hour cap.
    pub(crate) fn create(dir: &Path, name: &str) -> Result<Self> {
        Self::create_with_cap(dir, name, MAX_SPOOL_BYTES)
    }

    /// Same as [`Spool::create`] with an explicit byte cap (used by tests and
    /// by callers that need a shorter meeting budget).
    pub(crate) fn create_with_cap(dir: &Path, name: &str, max_bytes: u64) -> Result<Self> {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("failed to create spool directory: {}", dir.display()))?;
        let path = dir.join(format!("{name}.pcm"));
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&path)
            .with_context(|| format!("failed to create spool: {}", path.display()))?;

        Ok(Self {
            path,
            writer: BufWriter::new(file),
            max_bytes,
            bytes_written: 0,
        })
    }

    /// Appends `samples` as clamped `i16`, stopping at the configured cap.
    pub(crate) fn append(&mut self, samples: &[f32]) -> Result<()> {
        let remaining_bytes = self.max_bytes.saturating_sub(self.bytes_written);
        let remaining_samples = (remaining_bytes / BYTES_PER_SAMPLE) as usize;
        let take = samples.len().min(remaining_samples);
        if take == 0 {
            return Ok(());
        }

        let mut bytes = Vec::with_capacity(take * BYTES_PER_SAMPLE as usize);
        for &sample in &samples[..take] {
            bytes.extend_from_slice(&to_i16(sample).to_le_bytes());
        }
        self.writer
            .write_all(&bytes)
            .with_context(|| format!("failed to write spool: {}", self.path.display()))?;
        self.bytes_written += bytes.len() as u64;
        Ok(())
    }

    pub(crate) fn flush(&mut self) -> Result<()> {
        self.writer
            .flush()
            .with_context(|| format!("failed to flush spool: {}", self.path.display()))
    }

    /// Appends `samples` of digital silence, stopping at the configured cap.
    /// Used to keep a loopback spool aligned with the session clock when the
    /// output endpoint is idle and delivers no packets.
    pub(crate) fn append_silence(&mut self, samples: usize) -> Result<()> {
        const ZERO_BLOCK: [u8; 8_192] = [0u8; 8_192];
        let remaining_samples =
            self.max_bytes.saturating_sub(self.bytes_written) / BYTES_PER_SAMPLE;
        let mut left = samples.min(remaining_samples as usize);
        while left > 0 {
            let take = left.min(ZERO_BLOCK.len() / BYTES_PER_SAMPLE as usize);
            let bytes = &ZERO_BLOCK[..take * BYTES_PER_SAMPLE as usize];
            self.writer
                .write_all(bytes)
                .with_context(|| format!("failed to write spool: {}", self.path.display()))?;
            self.bytes_written += bytes.len() as u64;
            left -= take;
        }
        Ok(())
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn duration_secs(&self) -> f64 {
        self.bytes_written as f64 / BYTES_PER_SAMPLE as f64 / SAMPLE_RATE as f64
    }

    pub(crate) fn is_full(&self) -> bool {
        self.bytes_written >= self.max_bytes
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        let _ = self.writer.flush();
    }
}

/// Reads a spool back as normalized `f32` samples. Spools are written as
/// whole `i16` pairs, so a trailing partial sample (never produced by
/// [`Spool::append`]) is ignored rather than failing the whole meeting.
pub(crate) fn read_samples(path: &Path) -> Result<Vec<f32>> {
    let bytes =
        std::fs::read(path).with_context(|| format!("failed to read spool: {}", path.display()))?;
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair) as f32 / 32768.0)
        .collect())
}

/// Deletes a spool file. Missing files are already deleted, so this is
/// idempotent — the session cleanup paths may race with each other.
pub(crate) fn delete(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err).with_context(|| format!("failed to delete spool: {}", path.display())),
    }
}

/// Converts a normalized sample to `i16`, clamping out-of-range input.
fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "offrecord-spool-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn append_should_round_trip_samples_through_disk() {
        let dir = temp_dir("round-trip");
        let mut spool = Spool::create(&dir, "channel").unwrap();
        spool.append(&[0.0, 0.5, -0.5, 0.25]).unwrap();
        spool.flush().unwrap();
        let path = spool.path().to_path_buf();

        let bytes = std::fs::read(&path).unwrap();
        let decoded: Vec<f32> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0)
            .collect();

        assert_eq!(decoded.len(), 4);
        for (actual, expected) in decoded.iter().zip([0.0, 0.5, -0.5, 0.25]) {
            assert!((actual - expected).abs() < 1e-4, "{actual} != {expected}");
        }
        delete(&path).unwrap();
    }

    #[test]
    fn append_should_stop_at_the_byte_cap() {
        let dir = temp_dir("cap");
        // 3 samples = 6 bytes.
        let mut spool = Spool::create_with_cap(&dir, "channel", 6).unwrap();
        spool.append(&[0.1, 0.2, 0.3, 0.4]).unwrap();
        spool.flush().unwrap();

        assert_eq!(spool.duration_secs(), 3.0 / SAMPLE_RATE as f64);
        assert!(spool.is_full());
        delete(spool.path()).unwrap();
    }

    #[test]
    fn append_silence_should_write_zeros_up_to_the_cap() {
        let dir = temp_dir("silence");
        // 4 samples = 8 bytes, then ask for 10 samples of silence.
        let mut spool = Spool::create_with_cap(&dir, "channel", 8).unwrap();
        spool.append_silence(10).unwrap();
        spool.flush().unwrap();
        let path = spool.path().to_path_buf();

        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 8);
        assert!(bytes.iter().all(|&b| b == 0));
        assert_eq!(spool.duration_secs(), 4.0 / SAMPLE_RATE as f64);
        assert!(spool.is_full());
        delete(&path).unwrap();
    }

    #[test]
    fn append_should_clamp_out_of_range_samples() {
        let dir = temp_dir("clamp");
        let mut spool = Spool::create(&dir, "channel").unwrap();
        spool.append(&[2.0, -2.0]).unwrap();
        spool.flush().unwrap();
        let path = spool.path().to_path_buf();

        let bytes = std::fs::read(&path).unwrap();
        let decoded: Vec<i16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();

        assert_eq!(decoded, vec![i16::MAX, i16::MIN + 1]);
        delete(&path).unwrap();
    }

    #[test]
    fn delete_should_be_idempotent() {
        let dir = temp_dir("delete");
        let spool = Spool::create(&dir, "channel").unwrap();
        let path = spool.path().to_path_buf();
        drop(spool);

        delete(&path).unwrap();
        delete(&path).unwrap();

        assert!(!path.exists());
    }

    #[test]
    fn create_should_truncate_an_existing_spool() {
        let dir = temp_dir("truncate");
        let mut first = Spool::create(&dir, "channel").unwrap();
        first.append(&[0.5; 100]).unwrap();
        first.flush().unwrap();
        let path = first.path().to_path_buf();
        drop(first);

        let second = Spool::create(&dir, "channel").unwrap();

        assert_eq!(std::fs::metadata(second.path()).unwrap().len(), 0);
        assert_eq!(second.duration_secs(), 0.0);
        delete(&path).unwrap();
    }
}
