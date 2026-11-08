//! Microphone channel: the existing cpal input path with no dictation cap.
//!
//! Dictation stops after five minutes because a forgotten hotkey would grow
//! RAM without bound. Meetings are expected to run for hours, so the bound is
//! the spool cap instead (TASK-004).

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, StreamTrait};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::audio::{build_input_stream_with, resolve_input_device, rms_level};

use super::resample::StreamResampler;
use super::spool::Spool;
use super::ChannelLevels;

const STOP_POLL: Duration = Duration::from_millis(20);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(3);

/// Starts the mic capture thread and waits for it to open the device, so a
/// missing or busy mic fails `MeetingSession::start` instead of silently
/// recording one channel.
pub(crate) fn spawn(
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    spool: Spool,
    mic_device_id: Option<String>,
) -> Result<JoinHandle<Result<()>>> {
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    let thread_stop = Arc::clone(&stop);
    let handle = thread::Builder::new()
        .name("meeting-mic-capture".into())
        .spawn(move || run(thread_stop, levels, spool, mic_device_id, ready_tx))
        .context("failed to spawn mic capture thread")?;

    match ready_rx.recv_timeout(STARTUP_TIMEOUT) {
        Ok(Ok(())) => Ok(handle),
        Ok(Err(message)) => {
            let _ = handle.join();
            anyhow::bail!("mic capture failed to start: {message}")
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            let _ = handle.join();
            anyhow::bail!("mic capture did not start within {STARTUP_TIMEOUT:?}")
        }
    }
}

fn run(
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    mut spool: Spool,
    mic_device_id: Option<String>,
    ready: SyncSender<Result<(), String>>,
) -> Result<()> {
    let device = match resolve_input_device(mic_device_id.as_deref()) {
        Ok(device) => device,
        Err(err) => {
            let _ = ready.send(Err(err.to_string()));
            return Err(err);
        }
    };
    let config = match device.default_input_config() {
        Ok(config) => config,
        Err(err) => {
            let err = anyhow::anyhow!(
                "failed to get default input config — is the mic in use by another app? ({err})"
            );
            let _ = ready.send(Err(err.to_string()));
            return Err(err);
        }
    };
    let mut resampler = match StreamResampler::new(config.sample_rate().0, config.channels()) {
        Ok(resampler) => resampler,
        Err(err) => {
            let _ = ready.send(Err(err.to_string()));
            return Err(err);
        }
    };

    let buffer: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
    let callback_buffer = Arc::clone(&buffer);
    let stream = match build_input_stream_with(
        &device,
        &config.config(),
        config.sample_format(),
        move |samples| callback_buffer.lock().extend_from_slice(samples),
    ) {
        Ok(stream) => stream,
        Err(err) => {
            let _ = ready.send(Err(err.to_string()));
            return Err(err);
        }
    };
    if let Err(err) = stream.play() {
        let err = anyhow::anyhow!("failed to start mic stream: {err}");
        let _ = ready.send(Err(err.to_string()));
        return Err(err);
    }
    let _ = ready.send(Ok(()));

    let mut pending: Vec<f32> = Vec::new();
    while !stop.load(Ordering::Relaxed) && !spool.is_full() {
        thread::sleep(STOP_POLL);
        pending.append(&mut buffer.lock());
        if pending.is_empty() {
            continue;
        }
        let mono = resampler.push_interleaved(&pending)?;
        pending.clear();
        if !mono.is_empty() {
            spool.append(&mono)?;
            levels.set_mic(rms_level(&mono));
        }
    }
    drop(stream); // stops the cpal callback before flushing the resampler tail

    let tail = resampler.finish()?;
    if !tail.is_empty() {
        spool.append(&tail)?;
    }
    spool.flush()?;
    Ok(())
}
