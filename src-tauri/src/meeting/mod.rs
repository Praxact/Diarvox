//! Meeting capture core (Phase 1): dual-channel Windows audio → 16 kHz mono PCM spools.
//!
//! Phase 2 wires this module into Tauri commands. Until then the public surface
//! is exercised only by unit tests and the manual hardware-spike harness.
#![allow(dead_code)] // Phase 2 wires these items into commands and events.

mod capture_mic;
#[cfg(windows)]
mod capture_windows;
mod merge;
pub(crate) mod pipeline;
mod resample;
mod session;
mod spool;

pub(crate) use session::MeetingSession;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread::JoinHandle;

/// A recording session plus its level-monitor thread. `AppState` stores at
/// most one, which is how the single-session rule is enforced (TASK-009).
pub(crate) struct ActiveMeeting {
    pub(crate) session: MeetingSession,
    monitor_stop: Arc<AtomicBool>,
    monitor: Option<JoinHandle<()>>,
}

impl ActiveMeeting {
    pub(crate) fn new(
        session: MeetingSession,
        monitor_stop: Arc<AtomicBool>,
        monitor: Option<JoinHandle<()>>,
    ) -> Self {
        Self {
            session,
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

use std::sync::atomic::{AtomicU32, Ordering};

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
