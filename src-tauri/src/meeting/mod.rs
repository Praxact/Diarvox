//! Meeting capture core: dual-channel system + mic audio → 16 kHz mono PCM spools.
//!
//! Windows captures the output endpoint via WASAPI loopback. Linux captures the
//! default sink monitor via `parec`.
#![allow(dead_code)] // Some items are only exercised by tests on one platform.

#[cfg(target_os = "linux")]
mod capture_linux;
mod capture_mic;
#[cfg(windows)]
mod capture_windows;
mod merge;
pub(crate) mod pipeline;
mod resample;
mod session;
mod spool;

pub(crate) use session::MeetingSession;
pub(crate) use spool::read_samples;

use anyhow::{Context, Result};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::settings::MeetingSpeakerMode;

/// A recording session plus its level-monitor thread. `AppState` stores at
/// most one, which is how the single-session rule is enforced (TASK-009).
///
/// `speakers` and `keep_audio` are snapshotted at start: `meeting_stop` reads
/// them from here, not from settings or UI state, so later changes cannot
/// alter the transcript or recording choice of the meeting already running.
pub(crate) struct ActiveMeeting {
    pub(crate) session: MeetingSession,
    pub(crate) speakers: MeetingSpeakerMode,
    pub(crate) keep_audio: bool,
    monitor_stop: Arc<AtomicBool>,
    monitor: Option<JoinHandle<()>>,
}

impl ActiveMeeting {
    pub(crate) fn new(
        session: MeetingSession,
        speakers: MeetingSpeakerMode,
        keep_audio: bool,
        monitor_stop: Arc<AtomicBool>,
        monitor: Option<JoinHandle<()>>,
    ) -> Self {
        Self {
            session,
            speakers,
            keep_audio,
            monitor_stop,
            monitor,
        }
    }

    /// Stops and joins the monitor thread. Safe to call more than once.
    pub(crate) fn stop_monitor(&mut self) {
        self.monitor_stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.monitor.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ActiveMeeting {
    fn drop(&mut self) {
        self.stop_monitor();
    }
}

/// Sample rate every channel is spooled at; matches the Whisper pipeline.
pub(crate) const SAMPLE_RATE: u32 = 16_000;

/// Lock-free per-channel RMS levels, polled by the UI at ~20 Hz.
#[derive(Default)]
pub(crate) struct ChannelLevels {
    system: AtomicU32,
    mic: AtomicU32,
}

impl ChannelLevels {
    pub(crate) fn set_system(&self, level: f32) {
        self.system.store(level.to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn set_mic(&self, level: f32) {
        self.mic.store(level.to_bits(), Ordering::Relaxed);
    }

    /// Returns `(system, mic)` levels in `[0, 1]`.
    pub(crate) fn get(&self) -> (f32, f32) {
        (
            f32::from_bits(self.system.load(Ordering::Relaxed)),
            f32::from_bits(self.mic.load(Ordering::Relaxed)),
        )
    }
}

/// Longest a capture thread may take to open its device before startup fails.
const CAPTURE_STARTUP_TIMEOUT: Duration = Duration::from_secs(3);

/// Spawns a capture thread and waits for its readiness handshake, so a channel
/// that cannot open its device fails `MeetingSession::start` instead of
/// recording the other channel silently. `channel` names the source in errors.
pub(crate) fn spawn_capture<F>(
    thread_name: &str,
    channel: &str,
    stop: Arc<AtomicBool>,
    run: F,
) -> Result<JoinHandle<Result<()>>>
where
    F: FnOnce(Arc<AtomicBool>, SyncSender<Result<(), String>>) -> Result<()> + Send + 'static,
{
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    let thread_stop = Arc::clone(&stop);
    let handle = thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || run(thread_stop, ready_tx))
        .with_context(|| format!("failed to spawn {channel} capture thread"))?;

    match ready_rx.recv_timeout(CAPTURE_STARTUP_TIMEOUT) {
        Ok(Ok(())) => Ok(handle),
        Ok(Err(message)) => {
            let _ = handle.join();
            anyhow::bail!("{channel} capture failed to start: {message}")
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            let _ = handle.join();
            anyhow::bail!("{channel} capture did not start within {CAPTURE_STARTUP_TIMEOUT:?}")
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::PathBuf;

    /// Empty scratch directory unique to `scope` + `name` for this process.
    pub(crate) fn temp_dir(scope: &str, name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "diarvox-{scope}-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_levels_round_trip_both_channels() {
        let levels = ChannelLevels::default();
        levels.set_system(0.25);
        levels.set_mic(0.75);

        assert_eq!(levels.get(), (0.25, 0.75));
    }

    #[test]
    fn channel_levels_start_at_zero() {
        assert_eq!(ChannelLevels::default().get(), (0.0, 0.0));
    }
}
