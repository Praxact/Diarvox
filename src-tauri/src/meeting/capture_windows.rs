//! System-audio channel: shared-mode WASAPI loopback on the default render endpoint.
//!
//! This is the Windows equivalent of Chromium's `audio: "loopback"` capture
//! (CON-002). We open the render endpoint as a capture client, request 48 kHz
//! stereo f32 with automatic conversion, and resample to 16 kHz mono while
//! spooling — never buffering the meeting in RAM (REQ-005).

use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use wasapi::{
    initialize_mta, AudioCaptureClient, AudioClient, DeviceEnumerator, Direction, Handle,
    SampleType, StreamMode, WasapiError, WaveFormat,
};

use crate::audio::rms_level;

use super::resample::StreamResampler;
use super::spool::Spool;
use super::ChannelLevels;
use super::SAMPLE_RATE;

/// Loopback is captured at the engine's native rate; resampling happens here.
const CAPTURE_RATE: u32 = 48_000;
const CAPTURE_CHANNELS: u16 = 2;

/// Longest we block on the WASAPI event before re-checking the stop flag.
const STOP_POLL_MS: u32 = 50;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(3);

/// `AUDCLNT_E_DEVICE_INVALIDATED` — the endpoint disappeared (device switch,
/// unplug, driver restart). The session rebuilds the client and keeps recording.
const AUDCLNT_E_DEVICE_INVALIDATED: u32 = 0x8889_0004;

/// Gaps shorter than this are packet jitter, not idle silence.
const MIN_GAP_SECS: f64 = 0.05;

/// Starts the system capture thread and waits for the client to initialize, so
/// a missing output device fails `MeetingSession::start` instead of recording
/// one channel silently.
pub(crate) fn spawn(
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    spool: Spool,
    started: Instant,
) -> Result<JoinHandle<Result<()>>> {
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    let thread_stop = Arc::clone(&stop);
    let handle = thread::Builder::new()
        .name("meeting-system-capture".into())
        .spawn(move || run(thread_stop, levels, spool, started, ready_tx))
        .context("failed to spawn system capture thread")?;

    match ready_rx.recv_timeout(STARTUP_TIMEOUT) {
        Ok(Ok(())) => Ok(handle),
        Ok(Err(message)) => {
            let _ = handle.join();
            anyhow::bail!("system audio capture failed to start: {message}")
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            let _ = handle.join();
            anyhow::bail!("system audio capture did not start within {STARTUP_TIMEOUT:?}")
        }
    }
}

fn run(
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    mut spool: Spool,
    started: Instant,
    ready: SyncSender<Result<(), String>>,
) -> Result<()> {
    if let Err(err) = initialize_mta()
        .ok()
        .context("failed to initialize COM (MTA) on the capture thread")
    {
        let _ = ready.send(Err(err.to_string()));
        return Err(err);
    }

    let mut capture = match SystemCapture::open() {
        Ok(capture) => capture,
        Err(err) => {
            let _ = ready.send(Err(err.to_string()));
            return Err(err);
        }
    };
    let mut resampler = match StreamResampler::new(CAPTURE_RATE, CAPTURE_CHANNELS) {
        Ok(resampler) => resampler,
        Err(err) => {
            let _ = ready.send(Err(err.to_string()));
            return Err(err);
        }
    };
    let _ = ready.send(Ok(()));

    let mut queue: VecDeque<u8> = VecDeque::with_capacity(capture.blockalign * 8_192);
    while !stop.load(Ordering::Relaxed) && !spool.is_full() {
        let info = match capture.capture_client.read_from_device_to_deque(&mut queue) {
            Ok(info) => info,
            Err(err) if is_device_invalidated(&err) => {
                capture = SystemCapture::open()
                    .context("failed to reopen system audio after the output device changed")?;
                continue;
            }
            Err(err) => return Err(err).context("WASAPI loopback read failed"),
        };

        if queue.is_empty() {
            // No packet yet; wake periodically so Stop is noticed promptly.
            let _ = capture.event.wait_for_event(STOP_POLL_MS);
            continue;
        }

        let mut bytes: Vec<u8> = queue.drain(..).collect();
        if info.flags.silent {
            // Silent packets carry undefined buffer contents; write true silence.
            bytes.fill(0);
        }
        let samples = bytes_to_f32(&bytes);
        let mono = resampler.push_interleaved(&samples)?;
        if !mono.is_empty() {
            // Loopback stops delivering packets while the endpoint is idle;
            // pad the gap so this spool stays on the session clock.
            let audio_end = started.elapsed().as_secs_f64();
            let audio_start = audio_end - mono.len() as f64 / SAMPLE_RATE as f64;
            pad_spool_to(&mut spool, audio_start)?;
            spool.append(&mono)?;
            levels.set_system(rms_level(&mono));
        }
    }

    let tail = resampler.finish()?;
    if !tail.is_empty() {
        spool.append(&tail)?;
    }
    pad_spool_to(&mut spool, started.elapsed().as_secs_f64())?;
    spool.flush()?;
    Ok(())
}

/// Pads `spool` with silence up to `target_secs`, ignoring packet jitter.
fn pad_spool_to(spool: &mut Spool, target_secs: f64) -> Result<()> {
    let gap_secs = target_secs - spool.duration_secs();
    if gap_secs > MIN_GAP_SECS {
        spool.append_silence((gap_secs * SAMPLE_RATE as f64) as usize)?;
    }
    Ok(())
}

/// One initialized loopback client. Recreated when the output device changes.
struct SystemCapture {
    capture_client: AudioCaptureClient,
    event: Handle,
    audio_client: AudioClient,
    blockalign: usize,
}

impl SystemCapture {
    fn open() -> Result<Self> {
        let enumerator =
            DeviceEnumerator::new().context("failed to create the WASAPI device enumerator")?;
        let device = enumerator
            .get_default_device(&Direction::Render)
            .context("no default output device for system-audio loopback")?;
        let mut audio_client = device
            .get_iaudioclient()
            .context("failed to get the WASAPI audio client")?;
        let format = WaveFormat::new(
            32,
            32,
            &SampleType::Float,
            CAPTURE_RATE as usize,
            CAPTURE_CHANNELS as usize,
            None,
        );
        let (_default_period, min_period) = audio_client
            .get_device_period()
            .context("failed to query the WASAPI device period")?;
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: min_period,
        };
        audio_client
            .initialize_client(&format, &Direction::Capture, &mode)
            .context("failed to initialize the WASAPI loopback client")?;
        let event = audio_client
            .set_get_eventhandle()
            .context("failed to create the WASAPI event handle")?;
        let capture_client = audio_client
            .get_audiocaptureclient()
            .context("failed to get the WASAPI capture client")?;
        audio_client
            .start_stream()
            .context("failed to start the WASAPI loopback stream")?;

        Ok(Self {
            capture_client,
            event,
            audio_client,
            blockalign: format.get_blockalign() as usize,
        })
    }
}

impl Drop for SystemCapture {
    fn drop(&mut self) {
        let _ = self.audio_client.stop_stream();
    }
}

fn is_device_invalidated(err: &WasapiError) -> bool {
    matches!(err, WasapiError::Windows(inner) if inner.code().0 as u32 == AUDCLNT_E_DEVICE_INVALIDATED)
}

/// Decodes the interleaved little-endian f32 bytes WASAPI returned.
fn bytes_to_f32(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn bytes_to_f32_should_decode_little_endian_samples() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&0.5f32.to_le_bytes());
        bytes.extend_from_slice(&(-0.25f32).to_le_bytes());

        assert_eq!(bytes_to_f32(&bytes), vec![0.5, -0.25]);
    }

    #[test]
    fn bytes_to_f32_should_ignore_a_trailing_partial_sample() {
        let mut bytes = 0.5f32.to_le_bytes().to_vec();
        bytes.push(0x00);

        assert_eq!(bytes_to_f32(&bytes), vec![0.5]);
    }

    #[test]
    #[ignore = "manual hardware check: play audio, then run with --ignored --nocapture"]
    fn loopback_should_capture_frames_from_the_default_output() {
        initialize_mta().ok().unwrap();
        let capture = SystemCapture::open().unwrap();
        let mut queue = VecDeque::new();
        let mut frames = 0usize;
        let deadline = Instant::now() + Duration::from_secs(3);

        while Instant::now() < deadline {
            capture
                .capture_client
                .read_from_device_to_deque(&mut queue)
                .unwrap();
            frames += queue.len() / capture.blockalign;
            queue.clear();
            let _ = capture.event.wait_for_event(100);
        }

        assert!(frames > 0, "no loopback frames captured; is audio playing?");
    }
}
