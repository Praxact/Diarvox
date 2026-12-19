//! Meeting session lifecycle: both channels start and stop together.
//!
//! A session owns two capture threads and the two spool paths. The spools are
//! deleted on cancel and on drop unless `stop` handed them to the caller for
//! transcription (REQ-004 / DEC-004).

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

#[cfg(target_os = "linux")]
use super::capture_linux;
use super::capture_mic;
#[cfg(windows)]
use super::capture_windows;
use super::spool::{self, Spool};
use super::ChannelLevels;

pub(crate) const SYSTEM_SPOOL_NAME: &str = "meeting-system";
pub(crate) const MIC_SPOOL_NAME: &str = "meeting-mic";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionState {
    Capturing,
    Stopped,
    Cancelled,
}

/// Spool paths and duration handed to the transcription pipeline.
#[derive(Debug)]
pub(crate) struct MeetingRecording {
    pub(crate) system_path: PathBuf,
    pub(crate) mic_path: PathBuf,
    pub(crate) duration_secs: f64,
}

pub(crate) struct MeetingSession {
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    started: Instant,
    /// Approximate offset when microphone capture reported readiness, not the
    /// timestamp of the first captured microphone sample.
    mic_ready_at: Instant,
    state: SessionState,
    system_path: PathBuf,
    mic_path: PathBuf,
    system: Option<JoinHandle<Result<()>>>,
    mic: Option<JoinHandle<Result<()>>>,
    /// Set once `stop` hands the spools to the caller; keeps `Drop` from
    /// deleting audio that still has to be transcribed.
    persist: bool,
}

impl MeetingSession {
    /// Starts both channels and waits for each to open its device. If the mic
    /// fails, the already-started system channel is stopped and both spools are
    /// removed, so `start` is all-or-nothing.
    pub(crate) fn start(mic_device_id: Option<String>, spool_dir: &Path) -> Result<Self> {
        let system_spool = Spool::create(spool_dir, SYSTEM_SPOOL_NAME)?;
        let mic_spool = Spool::create(spool_dir, MIC_SPOOL_NAME)?;
        let system_path = system_spool.path().to_path_buf();
        let mic_path = mic_spool.path().to_path_buf();

        let stop = Arc::new(AtomicBool::new(false));
        let levels = Arc::new(ChannelLevels::default());
        let started = Instant::now();

        let system = match spawn_system_capture(
            Arc::clone(&stop),
            Arc::clone(&levels),
            system_spool,
            started,
        ) {
            Ok(handle) => handle,
            Err(err) => {
                delete_spools(&system_path, &mic_path);
                return Err(err);
            }
        };
        let mic = match capture_mic::spawn(
            Arc::clone(&stop),
            Arc::clone(&levels),
            mic_spool,
            mic_device_id,
        ) {
            Ok(handle) => handle,
            Err(err) => {
                stop.store(true, Ordering::Relaxed);
                let _ = join_capture(Some(system), "system");
                delete_spools(&system_path, &mic_path);
                return Err(err);
            }
        };
        let mic_ready_at = Instant::now();

        Ok(Self {
            stop,
            levels,
            started,
            mic_ready_at,
            state: SessionState::Capturing,
            system_path,
            mic_path,
            system: Some(system),
            mic: Some(mic),
            persist: false,
        })
    }

    /// Stops both channels and returns the spool paths for transcription.
    pub(crate) fn stop(&mut self) -> Result<MeetingRecording> {
        if self.state != SessionState::Capturing {
            bail!("meeting session is not capturing");
        }

        self.stop.store(true, Ordering::Relaxed);
        let system = join_capture(self.system.take(), "system");
        let mic = join_capture(self.mic.take(), "mic");
        self.state = SessionState::Stopped;

        system?;
        mic?;

        self.persist = true;
        Ok(self.recording())
    }

    /// Dictation variant of [`stop`](Self::stop): keeps both spools for
    /// fallback transcription even when a capture thread reports an error.
    /// Returns the recording plus the first channel join error, if any.
    pub(crate) fn stop_for_dictation(
        &mut self,
    ) -> Result<(MeetingRecording, Option<anyhow::Error>)> {
        if self.state != SessionState::Capturing {
            bail!("meeting session is not capturing");
        }

        self.stop.store(true, Ordering::Relaxed);
        self.persist = true;
        let system_error = join_capture(self.system.take(), "system").err();
        let mic_error = join_capture(self.mic.take(), "mic").err();
        self.state = SessionState::Stopped;

        Ok((self.recording(), system_error.or(mic_error)))
    }

    fn recording(&self) -> MeetingRecording {
        MeetingRecording {
            system_path: self.system_path.clone(),
            mic_path: self.mic_path.clone(),
            duration_secs: self.started.elapsed().as_secs_f64(),
        }
    }

    /// Stops both channels and deletes the spools.
    pub(crate) fn cancel(&mut self) -> Result<()> {
        self.stop.store(true, Ordering::Relaxed);
        let _ = join_capture(self.system.take(), "system");
        let _ = join_capture(self.mic.take(), "mic");
        self.state = SessionState::Cancelled;
        self.persist = false;

        let system = spool::delete(&self.system_path);
        let mic = spool::delete(&self.mic_path);
        system?;
        mic?;
        Ok(())
    }

    pub(crate) fn levels(&self) -> (f32, f32) {
        self.levels.get()
    }

    /// Shared level handle for the UI monitor thread. The atomics outlive the
    /// session, so a monitor already polling keeps reading zeros after stop.
    pub(crate) fn levels_handle(&self) -> Arc<ChannelLevels> {
        Arc::clone(&self.levels)
    }

    pub(crate) fn elapsed_secs(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Approximate offset from session start until microphone capture reported
    /// readiness. This is a capture-readiness hint, not the timestamp of the
    /// first microphone sample.
    pub(crate) fn mic_ready_offset_secs(&self) -> f64 {
        self.mic_ready_at
            .saturating_duration_since(self.started)
            .as_secs_f64()
    }

    pub(crate) fn state(&self) -> SessionState {
        self.state
    }

    #[cfg(test)]
    fn without_capture(spool_dir: &Path) -> Result<Self> {
        let system = Spool::create(spool_dir, SYSTEM_SPOOL_NAME)?;
        let mic = Spool::create(spool_dir, MIC_SPOOL_NAME)?;
        let system_path = system.path().to_path_buf();
        let mic_path = mic.path().to_path_buf();
        let started = Instant::now();

        Ok(Self {
            stop: Arc::new(AtomicBool::new(false)),
            levels: Arc::new(ChannelLevels::default()),
            started,
            mic_ready_at: started,
            state: SessionState::Capturing,
            system_path,
            mic_path,
            system: None,
            mic: None,
            persist: false,
        })
    }
}

impl Drop for MeetingSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = join_capture(self.system.take(), "system");
        let _ = join_capture(self.mic.take(), "mic");
        if !self.persist {
            delete_spools(&self.system_path, &self.mic_path);
        }
    }
}

#[cfg(windows)]
fn spawn_system_capture(
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    spool: Spool,
    started: Instant,
) -> Result<JoinHandle<Result<()>>> {
    capture_windows::spawn(stop, levels, spool, started)
}

#[cfg(target_os = "linux")]
fn spawn_system_capture(
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    spool: Spool,
    started: Instant,
) -> Result<JoinHandle<Result<()>>> {
    capture_linux::spawn(stop, levels, spool, started)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn spawn_system_capture(
    _stop: Arc<AtomicBool>,
    _levels: Arc<ChannelLevels>,
    _spool: Spool,
    _started: Instant,
) -> Result<JoinHandle<Result<()>>> {
    anyhow::bail!("meeting system audio capture is not available on this platform yet")
}

/// Joins a capture thread and surfaces both a panicked thread and an error
/// returned by the thread body. `None` means the channel was already joined.
fn join_capture(handle: Option<JoinHandle<Result<()>>>, channel: &str) -> Result<()> {
    match handle {
        Some(handle) => handle
            .join()
            .map_err(|_| anyhow::anyhow!("{channel} capture thread panicked"))?,
        None => Ok(()),
    }
}

/// Best-effort cleanup for the all-or-nothing startup path.
fn delete_spools(system_path: &Path, mic_path: &Path) {
    let _ = spool::delete(system_path);
    let _ = spool::delete(mic_path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::test_support::temp_dir;
    use crate::meeting::SAMPLE_RATE;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn stop_should_return_both_spool_paths() {
        let dir = temp_dir("session", "stop-paths");
        let mut session = MeetingSession::without_capture(&dir).unwrap();

        let recording = session.stop().unwrap();

        assert!(recording.system_path.ends_with("meeting-system.pcm"));
        assert!(recording.mic_path.ends_with("meeting-mic.pcm"));
        delete_spools(&recording.system_path, &recording.mic_path);
    }

    #[test]
    fn stop_should_mark_the_session_stopped() {
        let dir = temp_dir("session", "stop-state");
        let mut session = MeetingSession::without_capture(&dir).unwrap();

        let recording = session.stop().unwrap();

        assert_eq!(session.state(), SessionState::Stopped);
        delete_spools(&recording.system_path, &recording.mic_path);
    }

    #[test]
    fn stop_should_refuse_a_second_call() {
        let dir = temp_dir("session", "double-stop");
        let mut session = MeetingSession::without_capture(&dir).unwrap();
        let recording = session.stop().unwrap();

        let err = session.stop().unwrap_err();

        assert_eq!(err.to_string(), "meeting session is not capturing");
        delete_spools(&recording.system_path, &recording.mic_path);
    }

    #[test]
    fn cancel_should_delete_both_spools() {
        let dir = temp_dir("session", "cancel");
        let mut session = MeetingSession::without_capture(&dir).unwrap();
        let system_path = session.system_path.clone();
        let mic_path = session.mic_path.clone();
        assert!(system_path.exists() && mic_path.exists());

        session.cancel().unwrap();

        assert!(!system_path.exists());
        assert!(!mic_path.exists());
    }

    #[test]
    fn cancel_should_mark_the_session_cancelled() {
        let dir = temp_dir("session", "cancel-state");
        let mut session = MeetingSession::without_capture(&dir).unwrap();

        session.cancel().unwrap();

        assert_eq!(session.state(), SessionState::Cancelled);
    }

    #[test]
    fn drop_without_stop_should_delete_both_spools() {
        let dir = temp_dir("session", "drop");
        let system_path;
        let mic_path;
        {
            let session = MeetingSession::without_capture(&dir).unwrap();
            system_path = session.system_path.clone();
            mic_path = session.mic_path.clone();
        }

        assert!(!system_path.exists());
        assert!(!mic_path.exists());
    }

    #[test]
    fn drop_after_stop_should_keep_spools_for_transcription() {
        let dir = temp_dir("session", "keep");
        let system_path;
        let mic_path;
        {
            let mut session = MeetingSession::without_capture(&dir).unwrap();
            let recording = session.stop().unwrap();
            system_path = recording.system_path;
            mic_path = recording.mic_path;
        }

        assert!(system_path.exists());
        assert!(mic_path.exists());
        delete_spools(&system_path, &mic_path);
    }

    #[test]
    fn mic_ready_offset_should_be_non_negative() {
        let dir = temp_dir("session", "mic-ready-offset");
        let session = MeetingSession::without_capture(&dir).unwrap();

        assert!(session.mic_ready_offset_secs() >= 0.0);
    }

    #[test]
    fn stop_for_dictation_should_keep_spools_and_return_the_join_error() {
        let dir = temp_dir("session", "dictation-stop");
        let mut session = MeetingSession::without_capture(&dir).unwrap();
        session.system = Some(thread::spawn(|| -> Result<()> {
            bail!("system capture failed")
        }));

        let (recording, join_error) = session.stop_for_dictation().unwrap();
        let system_path = recording.system_path.clone();
        let mic_path = recording.mic_path.clone();

        assert_eq!(join_error.unwrap().to_string(), "system capture failed");
        drop(session);
        assert!(system_path.exists());
        assert!(mic_path.exists());
        delete_spools(&system_path, &mic_path);
    }

    #[test]
    fn join_capture_should_surface_a_channel_error() {
        let handle = thread::spawn(|| -> Result<()> { bail!("spool disk full") });

        let err = join_capture(Some(handle), "system").unwrap_err();

        assert_eq!(err.to_string(), "spool disk full");
    }

    #[test]
    fn join_capture_should_report_a_panicked_thread() {
        let handle = thread::spawn(|| -> Result<()> { panic!("boom") });

        let err = join_capture(Some(handle), "mic").unwrap_err();

        assert_eq!(err.to_string(), "mic capture thread panicked");
    }

    #[test]
    fn join_capture_should_accept_an_already_joined_channel() {
        assert!(join_capture(None, "system").is_ok());
    }

    #[test]
    #[ignore = "manual hardware spike: records 60 s of system + mic audio"]
    fn hardware_spike_records_both_channels() {
        let dir = temp_dir("session", "hardware-spike");
        let mut session = MeetingSession::start(None, &dir).unwrap();

        for second in 1..=60 {
            thread::sleep(Duration::from_secs(1));
            let (system, mic) = session.levels();
            println!("t={second}s system_rms={system:.4} mic_rms={mic:.4}");
        }

        let recording = session.stop().unwrap();
        let system_bytes = std::fs::metadata(&recording.system_path).unwrap().len();
        let mic_bytes = std::fs::metadata(&recording.mic_path).unwrap().len();
        let bytes_per_sec = SAMPLE_RATE as f64 * 2.0;
        let system_secs = system_bytes as f64 / bytes_per_sec;
        let mic_secs = mic_bytes as f64 / bytes_per_sec;
        println!(
            "duration={:.1}s system={system_bytes} B ({system_secs:.1}s) mic={mic_bytes} B ({mic_secs:.1}s)",
            recording.duration_secs
        );

        assert!(system_bytes > 0, "system channel spooled no audio");
        assert!(mic_bytes > 0, "mic channel spooled no audio");
        // Loopback delivers nothing while the output is idle, so the system
        // spool is silence-padded against the session clock. Both channels must
        // land within 2 s of the meeting length or the Phase 2 merge misaligns.
        for (channel, secs) in [("system", system_secs), ("mic", mic_secs)] {
            assert!(
                (secs - recording.duration_secs).abs() < 2.0,
                "{channel} spool is {secs:.1}s against a {:.1}s meeting",
                recording.duration_secs
            );
        }
        delete_spools(&recording.system_path, &recording.mic_path);
    }
}
