//! Tauri IPC for the meeting capture page.
//!
//! Thin adapters: validate the request, move the session out of `AppState`,
//! delegate capture and transcription to the domain modules, and translate
//! progress into `meeting:status` / `meeting:level` events.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use serde::Serialize;
use tauri::{Emitter, Manager, State};

use crate::meeting::pipeline::{self, PipelineConfig};
use crate::meeting::{ActiveMeeting, ChannelLevels, MeetingSession};
use crate::recordings::SavedRecording;
use crate::settings::MeetingSpeakerMode;
use crate::AppState;

pub(crate) const MEETING_STATUS_EVENT: &str = "meeting:status";
pub(crate) const MEETING_LEVEL_EVENT: &str = "meeting:level";
const LEVEL_POLL: Duration = Duration::from_millis(50);

/// Current capture state plus the latest levels, polled on page load.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct MeetingStatus {
    pub active: bool,
    pub elapsed_secs: f64,
    pub system_level: f32,
    pub mic_level: f32,
    /// Snapshot chosen at start; used when the page restores an active capture.
    pub keep_audio: bool,
}

impl MeetingStatus {
    fn inactive() -> Self {
        Self {
            active: false,
            elapsed_secs: 0.0,
            system_level: 0.0,
            mic_level: 0.0,
            keep_audio: false,
        }
    }
}

/// Status transition payload for `meeting:status`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct MeetingStatusEvent {
    pub state: String,
    pub message: Option<String>,
}

impl MeetingStatusEvent {
    fn new(state: &str, message: Option<String>) -> Self {
        Self {
            state: state.to_string(),
            message,
        }
    }
}

/// Level payload for `meeting:level`.
#[derive(Debug, Clone, Copy, Serialize)]
pub(crate) struct MeetingLevelEvent {
    pub system: f32,
    pub mic: f32,
}

/// Batch result returned by `meeting_stop`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct MeetingResult {
    pub transcript: String,
    /// Timestamped lines for the local-provider path; empty when the provider
    /// returned text only (cloud fallback).
    pub segments: Vec<MeetingSegment>,
    pub audio_secs: f32,
    pub latency_ms: u64,
    pub channel_count: usize,
    pub speaker_count: usize,
    pub label_error: Option<String>,
    /// Present when the user chose to keep audio and the WAV was saved.
    pub recording: Option<SavedRecording>,
    /// Present when audio retention was requested but saving failed; the
    /// transcript is still returned.
    pub recording_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct MeetingSegment {
    pub start_secs: f32,
    pub end_secs: f32,
    pub speaker: String,
    pub text: String,
}

/// Starts both capture channels. Fails when a meeting is already recording,
/// when consent has not been acknowledged, or when a capture device is
/// unavailable. The backend enforces consent as well as the UI.
///
/// `speakers` is the mode chosen on the meeting page and `keep_audio` is the
/// optional retention choice; both are snapshotted onto the active session so
/// later UI or setting changes cannot affect `meeting_stop`. Omitting
/// `keep_audio` keeps the default deletion behavior.
#[tauri::command]
pub(crate) fn meeting_start(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
    consent_ack: bool,
    speakers: MeetingSpeakerMode,
    keep_audio: Option<bool>,
) -> Result<MeetingStatus, String> {
    let keep_audio = keep_audio.unwrap_or(false);
    if !consent_ack {
        return Err("Acknowledge the recording notice before starting a meeting.".into());
    }
    // Persist the acknowledgement for the settings page, but still require the
    // per-session checkbox above (SEC-002).
    {
        let mut settings = state.settings.lock();
        if !settings.meeting_consent_ack {
            settings.meeting_consent_ack = true;
            if let Err(error) = settings.save() {
                eprintln!("meeting: failed to persist consent: {error:#}");
            }
        }
    }
    let settings = state.settings.lock().clone();

    let mut slot = state.meeting.lock();
    if slot.is_some() {
        return Err("A meeting is already recording. Stop or cancel it first.".into());
    }

    let spool_dir = std::env::temp_dir().join(format!("diarvox-meeting-{}", crate::now_unix_ms()));
    let session = match MeetingSession::start(settings.mic_device_id.clone(), &spool_dir) {
        Ok(session) => session,
        Err(error) => {
            let _ = std::fs::remove_dir(&spool_dir);
            return Err(format!("Could not start meeting capture: {error:#}"));
        }
    };

    let (system_level, mic_level) = session.levels();
    let elapsed_secs = session.elapsed_secs();
    let levels = session.levels_handle();
    let monitor_stop = Arc::new(AtomicBool::new(false));
    let monitor = spawn_level_monitor(window.clone(), levels, Arc::clone(&monitor_stop));
    *slot = Some(ActiveMeeting::new(
        session,
        speakers,
        keep_audio,
        monitor_stop,
        monitor,
    ));
    drop(slot);

    let _ = window.emit(
        MEETING_STATUS_EVENT,
        MeetingStatusEvent::new("capturing", None),
    );
    crate::set_tray_tooltip(window.app_handle(), "Diarvox — recording meeting…");
    Ok(MeetingStatus {
        active: true,
        elapsed_secs,
        system_level,
        mic_level,
        keep_audio,
    })
}

/// Stops both channels, runs the batch transcription, and returns the merged
/// transcript. The session is taken out of `AppState` before any await so a
/// second command sees "not recording" instead of deadlocking on the lock.
#[tauri::command]
pub(crate) async fn meeting_stop(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
) -> Result<MeetingResult, String> {
    let active = state
        .meeting
        .lock()
        .take()
        .ok_or_else(|| "No meeting is recording.".to_string())?;
    let settings = state.settings.lock().clone();
    let config = PipelineConfig {
        provider: settings.whisper_provider,
        model: settings.whisper_model,
        initial_prompt: (!settings.initial_prompt.trim().is_empty())
            .then_some(settings.initial_prompt),
        use_gpu: state.local_gpu_allowed(),
        speakers: active.speakers,
        echo_gate: settings.meeting_echo_gate,
        echo_threshold: settings.meeting_echo_threshold,
        consent_ack: settings.meeting_consent_ack,
        keep_audio: active.keep_audio,
    };
    let status_window = window.clone();

    let outcome =
        tokio::task::spawn_blocking(move || -> Result<pipeline::PipelineOutcome, String> {
            let mut active = active;
            active.stop_monitor();
            let recording = active
                .session
                .stop()
                .map_err(|error| format!("Could not stop meeting capture: {error:#}"))?;
            // Dropping the session now keeps the spools (stop handed them to
            // the pipeline); the pipeline's guard owns deletion.
            drop(active);
            pipeline::run(recording, &config, |state, message| {
                let _ = status_window.emit(
                    MEETING_STATUS_EVENT,
                    MeetingStatusEvent {
                        state: state.to_string(),
                        message: message.map(str::to_string),
                    },
                );
            })
            .map_err(|error| format!("{error:#}"))
        })
        .await
        .map_err(|error| format!("meeting transcription task failed: {error}"))?;

    match outcome {
        Ok(outcome) => {
            let _ = window.emit(MEETING_STATUS_EVENT, MeetingStatusEvent::new("done", None));
            crate::refresh_tray_tooltip(window.app_handle());
            Ok(MeetingResult {
                transcript: outcome.transcript,
                segments: outcome
                    .segments
                    .into_iter()
                    .map(|segment| MeetingSegment {
                        start_secs: segment.start_secs,
                        end_secs: segment.end_secs,
                        speaker: segment.speaker,
                        text: segment.text,
                    })
                    .collect(),
                audio_secs: outcome.audio_secs,
                latency_ms: outcome.latency_ms,
                channel_count: outcome.channel_count,
                speaker_count: outcome.speaker_count,
                label_error: outcome.label_error,
                recording: outcome.recording,
                recording_error: outcome.recording_error,
            })
        }
        Err(message) => {
            let _ = window.emit(
                MEETING_STATUS_EVENT,
                MeetingStatusEvent::new("error", Some(message.clone())),
            );
            crate::refresh_tray_tooltip(window.app_handle());
            Err(message)
        }
    }
}

/// Stops both channels and deletes the spools without transcribing.
#[tauri::command]
pub(crate) fn meeting_cancel(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let Some(mut active) = state.meeting.lock().take() else {
        return Ok(());
    };
    active.stop_monitor();
    active
        .session
        .cancel()
        .map_err(|error| format!("Could not cancel meeting capture: {error:#}"))?;
    let _ = window.emit(
        MEETING_STATUS_EVENT,
        MeetingStatusEvent::new("cancelled", None),
    );
    crate::refresh_tray_tooltip(window.app_handle());
    Ok(())
}

/// Returns whether a meeting is recording, the latest levels, and the
/// retention choice snapshotted for an active capture.
#[tauri::command]
pub(crate) fn meeting_status(state: State<'_, Arc<AppState>>) -> MeetingStatus {
    let slot = state.meeting.lock();
    let Some(active) = slot.as_ref() else {
        return MeetingStatus::inactive();
    };
    let (system, mic) = active.session.levels();
    MeetingStatus {
        active: true,
        elapsed_secs: active.session.elapsed_secs(),
        system_level: system,
        mic_level: mic,
        keep_audio: active.keep_audio,
    }
}

fn spawn_level_monitor(
    window: tauri::Window,
    levels: Arc<ChannelLevels>,
    stop: Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("meeting-levels".into())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let (system, mic) = levels.get();
                let _ = window.emit(MEETING_LEVEL_EVENT, MeetingLevelEvent { system, mic });
                std::thread::sleep(LEVEL_POLL);
            }
        })
        .map_err(|error| {
            eprintln!("meeting: failed to spawn level monitor: {error}");
            error
        })
        .ok()
}
