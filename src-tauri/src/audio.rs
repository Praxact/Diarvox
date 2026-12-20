//! Live audio capture and resampling — spec §3.2 + Step 2/3
//!
//! Captures from the default (or selected) WASAPI input via `cpal`,
//! buffers interleaved `f32`, then resamples to 16kHz mono for Whisper.
//! Driven by the hotkey hook (Start on Ctrl+Win down, Stop on release).

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hound::WavReader;
use parking_lot::Mutex;
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod aec;
mod speech_gate;

pub(crate) use speech_gate::{contains_speech, speech_regions};

use crate::meeting::{read_samples, MeetingSession};
use crate::now_unix_ms;

/// Safety cap for a single capture: toggle mode has no key release to end
/// recording, so without this a forgotten session would grow the sample
/// buffer (and the later Whisper run) without bound.
const MAX_CAPTURE_SECS: u64 = 300;

/// Scoped temporary directory for one AEC-assisted dictation capture.
struct DictationTempDir {
    path: PathBuf,
}

impl DictationTempDir {
    fn new() -> Result<Self> {
        for _ in 0..100 {
            let path = std::env::temp_dir().join(format!(
                "diarvox-dictation-{}-{}",
                std::process::id(),
                now_unix_ms()
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(err) => {
                    return Err(err).with_context(|| {
                        format!(
                            "failed to create dictation temp directory: {}",
                            path.display()
                        )
                    });
                }
            }
        }
        anyhow::bail!("failed to create a unique dictation temp directory")
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for DictationTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Captured 16 kHz mono audio plus the pre-normalization speech decision.
#[derive(Debug)]
pub(crate) struct CapturedAudio {
    pub(crate) samples: Vec<f32>,
    pub(crate) has_speech: bool,
}

impl CapturedAudio {
    /// True when the capture contains speech and can be sent to a provider.
    pub(crate) fn should_transcribe(&self) -> bool {
        self.has_speech && !self.samples.is_empty()
    }
}

/// Returns the explicit device name, treating `None`, an empty string, and the
/// legacy `"default"` sentinel as the system default.
fn explicit_mic_name(mic_device_id: Option<&str>) -> Option<&str> {
    mic_device_id.filter(|name| !name.is_empty() && *name != "default")
}

/// Warning logged when a selected microphone is unavailable and capture falls
/// back to the system default.
fn missing_mic_warning(requested: &str, default_name: Option<&str>) -> String {
    match default_name {
        Some(default_name) => format!(
            "warning: [mic] selected device \"{requested}\" not found; using system default \"{default_name}\""
        ),
        None => format!(
            "warning: [mic] selected device \"{requested}\" not found; using unnamed system default"
        ),
    }
}

/// Resolves the configured cpal input device. `None`, an empty string, and the
/// legacy `"default"` sentinel all mean the system default device. A selected
/// device that is unavailable falls back to the system default and logs once.
pub(crate) fn resolve_input_device(mic_device_id: Option<&str>) -> Result<cpal::Device> {
    let host = cpal::default_host();
    let Some(requested) = explicit_mic_name(mic_device_id) else {
        return host.default_input_device().context(
            "no input device available — check mic permissions and that a mic is connected",
        );
    };

    let found = host.input_devices().ok().and_then(|mut devices| {
        devices.find(|d| d.name().map(|n| n == requested).unwrap_or(false))
    });
    if let Some(device) = found {
        return Ok(device);
    }

    let default = host.default_input_device().with_context(|| {
        format!(
            "selected mic device not found: {requested}; no system default input device available"
        )
    })?;
    eprintln!(
        "{}",
        missing_mic_warning(requested, default.name().ok().as_deref())
    );
    Ok(default)
}

/// Builds a cpal input stream for the device's native format, forwarding
/// normalized f32 samples to `on_samples` while recording. Handles F32/I16/U16.
pub(crate) fn build_input_stream_with<F>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    mut on_samples: F,
) -> Result<cpal::Stream>
where
    F: FnMut(&[f32]) + Send + 'static,
{
    let err_fn = |err| eprintln!("cpal stream error: {err}");
    let stream = match sample_format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], _: &_| on_samples(data),
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => {
            let mut scratch: Vec<f32> = Vec::new();
            device.build_input_stream(
                config,
                move |data: &[i16], _: &_| {
                    scratch.clear();
                    scratch.extend(data.iter().map(|&s| s as f32 / 32768.0));
                    on_samples(&scratch);
                },
                err_fn,
                None,
            )
        }
        cpal::SampleFormat::U16 => {
            let mut scratch: Vec<f32> = Vec::new();
            device.build_input_stream(
                config,
                move |data: &[u16], _: &_| {
                    scratch.clear();
                    scratch.extend(data.iter().map(|&s| (s as f32 / 32768.0) - 1.0));
                    on_samples(&scratch);
                },
                err_fn,
                None,
            )
        }
        other => anyhow::bail!("unsupported sample format: {other:?}"),
    }
    .context("failed to build input stream")?;
    Ok(stream)
}

/// Builds a cpal input stream that appends normalized f32 samples to `buffer`.
fn build_input_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    buffer: &Arc<Mutex<Vec<f32>>>,
) -> Result<cpal::Stream> {
    let buf = Arc::clone(buffer);
    build_input_stream_with(device, config, sample_format, move |data| {
        buf.lock().extend_from_slice(data)
    })
}

/// Records until `stop` flips true (the hotkey hook sets it on Ctrl+Win release),
/// then resamples the buffered interleaved samples to 16kHz mono.
/// Runs on a dedicated blocking thread — never blocks the hook callback.
/// `mic_device_id` selects a specific cpal device by name (None = default).
/// `on_level` receives the smoothed mic level in [0,1] at ~20Hz for the overlay meter.
pub(crate) fn capture_until_stopped(
    stop: Arc<AtomicBool>,
    mic_device_id: Option<String>,
    on_level: impl Fn(f32),
) -> Result<CapturedAudio> {
    capture_stream_until(mic_device_id, |_| stop.load(Ordering::Relaxed), on_level)
}

/// Records for `duration` once the microphone stream is live. The timer
/// starts after `stream.play`, so device startup does not eat speech time.
pub(crate) fn capture_for(
    duration: Duration,
    mic_device_id: Option<String>,
    on_level: impl Fn(f32),
) -> Result<CapturedAudio> {
    capture_stream_until(mic_device_id, |elapsed| elapsed >= duration, on_level)
}

fn capture_stream_until<F>(
    mic_device_id: Option<String>,
    mut should_stop: F,
    on_level: impl Fn(f32),
) -> Result<CapturedAudio>
where
    F: FnMut(Duration) -> bool,
{
    let device = resolve_input_device(mic_device_id.as_deref())?;
    println!(
        "Using input device: {}",
        device.name().unwrap_or_else(|_| "unknown".into())
    );

    let supported_config = device
        .default_input_config()
        .context("failed to get default input config — is mic in use by another app?")?;
    let sample_rate = supported_config.sample_rate().0;
    let channels = supported_config.channels();
    let sample_format = supported_config.sample_format();
    println!(
        "Native config: {}Hz, {} channel(s), {:?} — will resample to 16kHz mono via rubato",
        sample_rate, channels, sample_format
    );

    let buffer: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
    let stream = build_input_stream(&device, &supported_config.config(), sample_format, &buffer)?;
    stream.play().context("failed to start input stream")?;

    // Record until the hook says release. Each 20ms tick folds newly arrived
    // raw samples into a smoothed level (fast attack, slow release) and
    // reports it at ~20Hz — cheap enough to never disturb capture.
    let mut checked_len = 0usize;
    let mut smooth = 0.0f32;
    let mut last_emit = Instant::now();
    let capture_started = Instant::now();
    while !should_stop(capture_started.elapsed())
        && capture_started.elapsed() < Duration::from_secs(MAX_CAPTURE_SECS)
    {
        std::thread::sleep(Duration::from_millis(20));
        let level = {
            let buf = buffer.lock();
            // Buffer only grows during capture, so this slice is always valid.
            let fresh = &buf[checked_len..];
            checked_len = buf.len();
            rms_level(fresh)
        };
        smooth = if level > smooth { level } else { smooth * 0.9 };
        if last_emit.elapsed() >= Duration::from_millis(50) {
            last_emit = Instant::now();
            on_level((smooth * METER_GAIN).clamp(0.0, 1.0));
        }
    }
    drop(stream); // stops capture

    let raw = buffer.lock().clone();
    if raw.is_empty() {
        anyhow::bail!("captured 0 samples — is mic muted or input volume 0?");
    }
    println!(
        "Captured {} raw samples ({}Hz x {}ch, {:.1}s)",
        raw.len(),
        sample_rate,
        channels,
        raw.len() as f32 / sample_rate as f32 / channels as f32
    );

    let resampled = resample_to_16k_mono(raw, sample_rate, channels)?;
    let captured = finalize_captured_audio(resampled);
    println!(
        "Resampled to 16kHz mono: {} samples ({:.1}s) — ready for Whisper",
        captured.samples.len(),
        captured.samples.len() as f32 / 16000.0
    );
    if captured.samples.len() < 1600 {
        anyhow::bail!("utterance too short (<0.1s at 16kHz) — hold longer");
    }
    Ok(captured)
}

/// Captures dictation with a system-reference channel for AEC. A failed
/// session startup falls back once to microphone-only capture while the user
/// is still recording; a stop requested during startup returns an error.
pub(crate) fn capture_until_stopped_with_echo_cancellation(
    stop: Arc<AtomicBool>,
    mic_device_id: Option<String>,
    on_level: impl Fn(f32),
) -> Result<CapturedAudio> {
    let temp_dir = DictationTempDir::new()?;
    match MeetingSession::start(mic_device_id.clone(), temp_dir.path()) {
        Ok(mut session) => capture_started_session(&mut session, stop.as_ref(), on_level),
        Err(err) => {
            drop(temp_dir);
            if stop.load(Ordering::Relaxed) {
                return Err(err).context(
                    "dictation stop was requested while AEC capture was starting; microphone fallback was not started",
                );
            }
            eprintln!(
                "warning: [AEC] startup fallback (capture startup failed); using microphone-only capture"
            );
            capture_until_stopped(stop, mic_device_id, on_level)
        }
    }
}

/// Records for `duration` once AEC capture is live. The timer starts after
/// both capture channels report ready, so startup cannot consume speech time.
pub(crate) fn capture_for_with_echo_cancellation(
    duration: Duration,
    mic_device_id: Option<String>,
    on_level: impl Fn(f32),
) -> Result<CapturedAudio> {
    let temp_dir = DictationTempDir::new()?;
    match MeetingSession::start(mic_device_id.clone(), temp_dir.path()) {
        Ok(mut session) => capture_started_session_for(&mut session, duration, on_level),
        Err(_) => {
            drop(temp_dir);
            eprintln!(
                "warning: [AEC] startup fallback (capture startup failed); using microphone-only capture"
            );
            capture_for(duration, mic_device_id, on_level)
        }
    }
}

/// Captures until `stop` or the safety cap, assuming `session` has started.
fn capture_started_session(
    session: &mut MeetingSession,
    stop: &AtomicBool,
    on_level: impl Fn(f32),
) -> Result<CapturedAudio> {
    capture_started_session_until(
        session,
        |elapsed| stop.load(Ordering::Relaxed) || elapsed >= MAX_CAPTURE_SECS as f64,
        on_level,
    )
}

fn capture_started_session_for(
    session: &mut MeetingSession,
    duration: Duration,
    on_level: impl Fn(f32),
) -> Result<CapturedAudio> {
    let started = Instant::now();
    capture_started_session_until(
        session,
        |elapsed| elapsed >= MAX_CAPTURE_SECS as f64 || started.elapsed() >= duration,
        on_level,
    )
}

fn capture_started_session_until(
    session: &mut MeetingSession,
    mut should_stop: impl FnMut(f64) -> bool,
    on_level: impl Fn(f32),
) -> Result<CapturedAudio> {
    const POLL_INTERVAL: Duration = Duration::from_millis(50);

    while !should_stop(session.elapsed_secs()) {
        std::thread::sleep(POLL_INTERVAL);
        let (_, mic_level) = session.levels();
        on_level((mic_level * METER_GAIN).clamp(0.0, 1.0));
    }

    let (recording, join_error) = session.stop_for_dictation()?;
    finish_dictation_capture(
        &recording.system_path,
        &recording.mic_path,
        join_error,
        session.mic_ready_offset_secs(),
    )
}

/// Reads the capture spools and returns AEC-cleaned audio, or the captured
/// microphone audio with one warning if the system reference or AEC fails.
fn finish_dictation_capture(
    system_path: &Path,
    mic_path: &Path,
    join_error: Option<anyhow::Error>,
    system_lead_secs: f64,
) -> Result<CapturedAudio> {
    let mic = read_samples(mic_path).context("failed to read dictation microphone spool")?;

    if join_error.is_some() {
        return Ok(microphone_only_fallback(mic, "capture channel failed"));
    }

    let system = match read_samples(system_path) {
        Ok(samples) => samples,
        Err(_) => return Ok(microphone_only_fallback(mic, "system spool read failed")),
    };

    match aec::cancel_echo(&mic, &system, system_lead_secs) {
        Ok(cleaned) if !cleaned.is_empty() => Ok(finalize_captured_audio(cleaned)),
        Ok(_) => Ok(microphone_only_fallback(mic, "AEC returned empty audio")),
        Err(_) => Ok(microphone_only_fallback(mic, "AEC failed")),
    }
}

fn microphone_only_fallback(mic: Vec<f32>, category: &str) -> CapturedAudio {
    eprintln!(
        "warning: [AEC] post-capture fallback ({category}); returning captured microphone audio"
    );
    finalize_captured_audio(mic)
}

/// Records speech presence before gain so low-level noise is not normalized
/// into apparent speech, then peak-normalizes for Whisper.
fn finalize_captured_audio(mut samples: Vec<f32>) -> CapturedAudio {
    let has_speech = contains_speech(&samples);
    peak_normalize(&mut samples, -3.0);
    CapturedAudio {
        samples,
        has_speech,
    }
}

/// Meter gain applied to the smoothed RMS before reporting. Raw mic RMS for
/// normal speech sits around 0.02–0.1, which barely moves the overlay wave
/// (it maps volume → amplitude 0.015+0.4·v); ×16 puts speech peaks mid-scale
/// while silence stays pinned near the 0.015 floor. Clamped to [0,1].
const METER_GAIN: f32 = 16.0;

/// RMS energy of `samples` in [0,1]. Computed on raw pre-normalization audio
/// so the overlay meter reflects as-heard loudness, not the -3dBFS transcription gain.
pub(crate) fn rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_squares: f32 = samples.iter().map(|s| s * s).sum();
    (sum_squares / samples.len() as f32).sqrt()
}

/// Peak-normalizes `samples` in-place to `target_db` dBFS (e.g., -3.0).
/// Single linear pass over the already-allocated `Vec<f32>` — `rustc` auto-vectorizes
/// to AVX/SSE, 0 alloc, microseconds. Skips silence (peak == 0.0).
pub(crate) fn peak_normalize(samples: &mut [f32], target_db: f32) {
    let peak = samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    if peak > 0.0 {
        let target_linear = 10.0f32.powf(target_db / 20.0);
        let gain = target_linear / peak;
        for s in samples.iter_mut() {
            *s *= gain;
        }
    }
}

/// Resamples interleaved raw samples at `input_rate`/`channels` to 16kHz mono f32.
/// - First de-interleaves/mixes to mono (average channels)
/// - Then rubato `SincFixedIn` if rate != 16000 (spec: real-time input must be converted, not rejected)
pub(crate) fn resample_to_16k_mono(
    interleaved: Vec<f32>,
    input_rate: u32,
    channels: u16,
) -> Result<Vec<f32>> {
    // 1. De-interleave / mix to mono
    let mono: Vec<f32> = if channels == 1 {
        interleaved
    } else {
        let ch = channels as usize;
        let frames = interleaved.len() / ch;
        let mut out = Vec::with_capacity(frames);
        for i in 0..frames {
            let mut sum = 0.0;
            for c in 0..ch {
                sum += interleaved[i * ch + c];
            }
            out.push(sum / ch as f32);
        }
        out
    };

    if input_rate == 16000 {
        return Ok(mono);
    }

    // 2. Rubato resample mono -> 16k.
    let ratio = 16000.0 / input_rate as f64;
    let params = SincInterpolationParameters {
        sinc_len: 256,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Linear,
        oversampling_factor: 256,
        window: WindowFunction::BlackmanHarris2,
    };
    let mut resampler = SincFixedIn::<f32>::new(ratio, 2.0, params, 1024, 1)
        .context("failed to create rubato resampler")?;

    // SincFixedIn wants exact `input_frames_next()` per `process` call and pads
    // short calls internally, so pad the input to a full-chunk multiple first.
    // The filter delay (`output_delay`) is dropped from the front afterwards
    // (spec reviewer #3) — otherwise every capture starts with warm-up slop.
    let chunk_size = resampler.input_frames_next();
    let delay = resampler.output_delay();
    let padded_len = mono.len().div_ceil(chunk_size) * chunk_size;
    let mut input = mono.clone();
    input.resize(padded_len, 0.0);

    let mut out_mono: Vec<f32> = Vec::with_capacity(padded_len * ratio as usize + 64);
    for chunk in input.chunks_exact(chunk_size) {
        let resampled = resampler
            .process(&[chunk.to_vec()], None)
            .context("rubato resample failed")?;
        out_mono.extend_from_slice(&resampled[0]);
    }

    // Drop the filter's warm-up delay from the start.
    if delay > 0 {
        if delay >= out_mono.len() {
            out_mono.clear();
        } else {
            out_mono.drain(0..delay);
        }
    }

    // Trim to the true output length. For very short inputs (shorter than the
    // filter warm-up), the resampler physically can't produce `expected_len`
    // samples, so cap at what's actually available instead of inventing data.
    let expected_len = (mono.len() as f64 * ratio) as usize;
    out_mono.truncate(expected_len.min(out_mono.len()));
    Ok(out_mono)
}

/// Decodes a hound reader's i16 samples into f32 in [-1, 1).
pub(crate) fn i16_samples_to_f32(
    reader: &mut WavReader<impl std::io::Read + std::io::Seek>,
) -> Result<Vec<f32>> {
    reader
        .samples::<i16>()
        .map(|s| s.map(|v| v as f32 / 32768.0))
        .collect::<Result<Vec<_>, _>>()
        .context("failed to decode WAV samples")
}

/// Loads 16kHz mono WAV and converts i16 -> f32 in [-1.0, 1.0].
/// Kept for tests/debug dumps — live path uses cpal+rubato, not hound (spec).
#[allow(dead_code)]
pub(crate) fn load_audio_samples(path: &Path) -> Result<Vec<f32>> {
    let mut reader =
        WavReader::open(path).with_context(|| format!("failed to open WAV: {}", path.display()))?;

    let spec = reader.spec();
    if spec.sample_rate != 16000 {
        anyhow::bail!(
            "unsupported sample rate {}Hz (expected 16kHz) for {} — resample to 16kHz mono: ffmpeg -i in.mp3 -ar 16000 -ac 1 {}",
            spec.sample_rate,
            path.display(),
            path.display()
        );
    }
    if spec.channels != 1 {
        anyhow::bail!(
            "unsupported channels {} (expected mono) for {} — convert to mono: ffmpeg -i in.mp3 -ac 1 {}",
            spec.channels,
            path.display(),
            path.display()
        );
    }

    let samples = i16_samples_to_f32(&mut reader)?;

    if samples.is_empty() {
        anyhow::bail!("audio file contains no samples: {}", path.display());
    }
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_mic_name_should_ignore_default_aliases() {
        assert_eq!(explicit_mic_name(None), None);
        assert_eq!(explicit_mic_name(Some("")), None);
        assert_eq!(explicit_mic_name(Some("default")), None);
    }

    #[test]
    fn explicit_mic_name_should_keep_device_name() {
        let name = "Headset (2 9ice Beats Solo3 Hands-Free AG Audio)";
        assert_eq!(explicit_mic_name(Some(name)), Some(name));
    }

    #[test]
    fn missing_mic_warning_should_include_requested_and_default() {
        assert_eq!(
            missing_mic_warning("Missing Mic", Some("Laptop Mic")),
            "warning: [mic] selected device \"Missing Mic\" not found; using system default \"Laptop Mic\""
        );
    }

    #[test]
    fn resample_should_keep_16k_mono_unchanged() {
        let mono_16k: Vec<f32> = vec![0.1; 16000];
        let out = resample_to_16k_mono(mono_16k.clone(), 16000, 1).unwrap();
        assert_eq!(out.len(), 16000);
        // first sample should be close
        assert!((out[0] - 0.1).abs() < 1e-5);
    }

    #[test]
    fn resample_should_mix_stereo_to_mono() {
        // 2 channels, 4 frames: [L0,R0, L1,R1, ...] -> mono avg
        let stereo_16k = vec![1.0, -1.0, 0.5, 0.5, -0.5, -0.5, 0.0, 0.0]; // 4 frames
        let out = resample_to_16k_mono(stereo_16k, 16000, 2).unwrap();
        assert_eq!(out.len(), 4);
        assert!((out[0] - 0.0).abs() < 1e-5); // (1 + -1)/2
        assert!((out[1] - 0.5).abs() < 1e-5); // (0.5+0.5)/2
    }

    #[test]
    fn resample_should_downsample_48k_to_16k() {
        // 48k mono 4800 samples (0.1s of audio) -> 16k should be ~1600 samples
        let mono_48k: Vec<f32> = vec![0.25; 4800];
        let out = resample_to_16k_mono(mono_48k, 48000, 1).unwrap();
        // 4800 * 16000/48000 = 1600 (filter delay trimmed from front)
        assert_eq!(out.len(), 1600);
        // Signal survives (constant input -> constant output).
        assert!((out[0] - 0.25).abs() < 1e-4);
    }

    #[test]
    fn resample_should_handle_short_input_gracefully() {
        // Pathological input shorter than the sinc filter warm-up (1000@48k).
        // Must not panic (regression for the old usize underflow) and must not
        // invent samples — length is capped at what the resampler produced.
        let mono_48k: Vec<f32> = vec![0.25; 1000];
        let out = resample_to_16k_mono(mono_48k, 48000, 1).unwrap();
        let expected = (1000.0 * 16000.0 / 48000.0) as usize; // 333
        assert!(!out.is_empty() && out.len() <= expected);
    }

    #[test]
    fn rms_level_should_measure_constant_tone() {
        let out = rms_level(&[0.5; 100]);
        assert!((out - 0.5).abs() < 1e-5);
    }

    #[test]
    fn rms_level_should_return_zero_for_silence_and_empty() {
        assert_eq!(rms_level(&[0.0; 100]), 0.0);
        assert_eq!(rms_level(&[]), 0.0);
    }

    #[test]
    fn peak_normalize_should_scale_to_minus_3db() {
        let mut samples = vec![0.1, -0.2, 0.05, 0.15];
        peak_normalize(&mut samples, -3.0);
        let peak = samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        let target = 10.0f32.powf(-3.0 / 20.0); // ~0.7079
        assert!((peak - target).abs() < 1e-5);
    }

    #[test]
    fn peak_normalize_should_handle_silence() {
        let mut samples = vec![0.0; 100];
        peak_normalize(&mut samples, -3.0);
        assert!(samples.iter().all(|&s| s == 0.0));
    }

    fn write_spool(path: &Path, samples: &[f32]) {
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &sample in samples {
            let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    fn tone(frequency: f32, amplitude: f32, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| {
                let phase = std::f32::consts::TAU * frequency * i as f32 / 16_000.0;
                phase.sin() * amplitude
            })
            .collect()
    }

    #[test]
    fn dictation_temp_dir_should_be_removed_on_drop() {
        let path;
        {
            let dir = DictationTempDir::new().unwrap();
            path = dir.path().to_path_buf();
            let name = path.file_name().unwrap().to_string_lossy();
            assert!(name.starts_with("diarvox-dictation-"));
            std::fs::write(path.join("capture.pcm"), b"audio").unwrap();
        }

        assert!(!path.exists());
    }

    #[test]
    fn dictation_finish_should_return_three_seconds_when_audio_is_playing() {
        let dir = DictationTempDir::new().unwrap();
        let system_path = dir.path().join("meeting-system.pcm");
        let mic_path = dir.path().join("meeting-mic.pcm");
        let system = tone(220.0, 0.4, 48_000);
        let mic: Vec<f32> = system
            .iter()
            .enumerate()
            .map(|(i, sample)| {
                sample * 0.5 + (std::f32::consts::TAU * 440.0 * i as f32 / 16_000.0).sin() * 0.05
            })
            .collect();
        write_spool(&system_path, &system);
        write_spool(&mic_path, &mic);

        let out = finish_dictation_capture(&system_path, &mic_path, None, 0.02).unwrap();

        assert_eq!(out.samples.len(), 48_000);
        assert!(out.samples.len() >= 1600);
        assert!(out.samples.iter().all(|sample| sample.is_finite()));
        assert!(out.has_speech);
    }

    #[test]
    fn dictation_finish_should_preserve_microphone_when_channel_join_fails() {
        let dir = DictationTempDir::new().unwrap();
        let system_path = dir.path().join("meeting-system.pcm");
        let mic_path = dir.path().join("meeting-mic.pcm");
        let mic = tone(440.0, 0.25, 4_800);
        write_spool(&mic_path, &mic);

        let out = finish_dictation_capture(
            &system_path,
            &mic_path,
            Some(anyhow::anyhow!("simulated system-channel failure")),
            0.02,
        )
        .unwrap();

        assert_eq!(out.samples.len(), mic.len());
        let peak = out
            .samples
            .iter()
            .map(|sample| sample.abs())
            .fold(0.0, f32::max);
        let target = 10.0f32.powf(-3.0 / 20.0);
        assert!((peak - target).abs() < 1e-4);
        assert!(out.has_speech);
    }

    #[test]
    fn dictation_finish_should_preserve_microphone_when_system_spool_is_unreadable() {
        let dir = DictationTempDir::new().unwrap();
        let system_path = dir.path().join("meeting-system.pcm");
        let mic_path = dir.path().join("meeting-mic.pcm");
        let mic = tone(330.0, 0.2, 3_200);
        write_spool(&mic_path, &mic);

        let out = finish_dictation_capture(&system_path, &mic_path, None, 0.02).unwrap();

        assert_eq!(out.samples.len(), mic.len());
        assert!(out.has_speech);
    }

    #[test]
    fn dictation_finish_should_mark_digital_silence_as_no_speech() {
        let dir = DictationTempDir::new().unwrap();
        let system_path = dir.path().join("meeting-system.pcm");
        let mic_path = dir.path().join("meeting-mic.pcm");
        let system = tone(220.0, 0.4, 4_800);
        write_spool(&system_path, &system);
        write_spool(&mic_path, &vec![0.0; 4_800]);

        let out = finish_dictation_capture(&system_path, &mic_path, None, 0.02).unwrap();

        assert!(!out.has_speech);
        assert!(!out.should_transcribe());
    }

    #[test]
    fn dictation_finish_should_mark_speech_as_present() {
        let dir = DictationTempDir::new().unwrap();
        let system_path = dir.path().join("meeting-system.pcm");
        let mic_path = dir.path().join("meeting-mic.pcm");
        let mic = tone(440.0, 0.25, 4_800);
        write_spool(&mic_path, &mic);

        let out = finish_dictation_capture(&system_path, &mic_path, None, 0.02).unwrap();

        assert!(out.has_speech);
        assert!(out.should_transcribe());
    }

    #[test]
    fn finalize_captured_audio_should_gate_before_peak_normalization() {
        let captured = finalize_captured_audio(vec![0.001; 16_000]);

        assert!(!captured.has_speech);
        let peak = captured
            .samples
            .iter()
            .map(|sample| sample.abs())
            .fold(0.0, f32::max);
        assert!(peak > 0.5);
        assert!(!captured.should_transcribe());
    }

    #[test]
    fn captured_audio_should_require_speech_flag_and_samples() {
        let flagged = CapturedAudio {
            samples: vec![0.1; 1_600],
            has_speech: false,
        };
        let empty = CapturedAudio {
            samples: Vec::new(),
            has_speech: true,
        };
        let audible = CapturedAudio {
            samples: vec![0.1; 1_600],
            has_speech: true,
        };

        assert!(!flagged.should_transcribe());
        assert!(!empty.should_transcribe());
        assert!(audible.should_transcribe());
    }

    #[test]
    fn dictation_finish_should_error_when_microphone_spool_is_unreadable() {
        let dir = DictationTempDir::new().unwrap();
        let system_path = dir.path().join("meeting-system.pcm");
        let mic_path = dir.path().join("meeting-mic.pcm");

        let err = finish_dictation_capture(&system_path, &mic_path, None, 0.02).unwrap_err();

        assert!(err
            .to_string()
            .contains("failed to read dictation microphone spool"));
    }
}
