use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hound::WavReader;
use parking_lot::Mutex;
use rubato::{Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use windows::Win32::Foundation::{GetLastError, HWND, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

mod qwen_cleanup;
use qwen_cleanup::clean_text_regex;

mod hotkey;
use hotkey::{parse_combo, set_combo, start_hotkey, HotkeyEvent};

mod paste;
use paste::inject_text;

mod settings;
use settings::DictationSettings;

mod startup;

mod whisper;
use whisper::{
    find_whisper_cli_path, find_whisper_model_path, transcribe_via_cli, WHISPER_MODEL_PATH,
};

// Tauri event emitted to the frontend overlay/settings on daemon state changes.
const STATUS_EVENT: &str = "dictation:status";



// ─────────────────────────────────────────────────────────────────────────────
// Live audio capture — spec §3.2 + Step 2/3: cpal WASAPI, rubato to 16kHz mono,
// driven by the hotkey hook (Start on Ctrl+Win down, Stop on release)
// ─────────────────────────────────────────────────────────────────────────────

/// Builds a cpal input stream for the device's native format, appending
/// normalized f32 samples to `buffer` while recording. Handles F32/I16/U16.
fn build_input_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    buffer: &Arc<Mutex<Vec<f32>>>,
) -> Result<cpal::Stream> {
    let err_fn = |err| eprintln!("cpal stream error: {err}");
    let buf = Arc::clone(buffer);
    let stream = match sample_format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], _: &_| buf.lock().extend_from_slice(data),
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config,
            move |data: &[i16], _: &_| buf.lock().extend(data.iter().map(|&s| s as f32 / 32768.0)),
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            config,
            move |data: &[u16], _: &_| {
                buf.lock().extend(data.iter().map(|&s| (s as f32 / 32768.0) - 1.0))
            },
            err_fn,
            None,
        ),
        other => anyhow::bail!("unsupported sample format: {other:?}"),
    }
    .context("failed to build input stream")?;
    Ok(stream)
}

/// Records until `stop` flips true (the hotkey hook sets it on Ctrl+Win release),
/// then resamples the buffered interleaved samples to 16kHz mono.
/// Runs on a dedicated blocking thread — never blocks the hook callback.
/// `mic_device_id` selects a specific cpal device by name (None = default).
fn capture_until_stopped(stop: Arc<AtomicBool>, mic_device_id: Option<String>) -> Result<Vec<f32>> {
    let host = cpal::default_host();
    let device = match mic_device_id {
        Some(name) => host
            .input_devices()
            .context("failed to enumerate input devices")?
            .find(|d| d.name().map(|n| n == name).unwrap_or(false))
            .with_context(|| format!("mic device not found: {name}")),
        None => host
            .default_input_device()
            .context("no input device available — check mic permissions and that a mic is connected"),
    }?;
    println!("Using input device: {}", device.name().unwrap_or_else(|_| "unknown".into()));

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

    // Record until the hook says release.
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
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
    println!(
        "Resampled to 16kHz mono: {} samples ({:.1}s) — ready for Whisper",
        resampled.len(),
        resampled.len() as f32 / 16000.0
    );
    if resampled.len() < 1600 {
        anyhow::bail!("utterance too short (<0.1s at 16kHz) — hold longer");
    }
    Ok(resampled)
}

/// Resamples interleaved raw samples at `input_rate`/`channels` to 16kHz mono f32.
/// - First de-interleaves/mixes to mono (average channels)
/// - Then rubato `SincFixedIn` if rate != 16000 (spec: real-time input must be converted, not rejected)
fn resample_to_16k_mono(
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

// ─────────────────────────────────────────────────────────────────────────────
// Tauri shell — spec §3.5 / Step 6
// ─────────────────────────────────────────────────────────────────────────────

/// Builds a 32x32 orange-filled RGBA icon (used when the bundle has no icon).
fn fallback_tray_icon() -> tauri::image::Image<'static> {
    const S: usize = 32;
    let mut rgba = vec![0u8; S * S * 4];
    let cx = (S as f32 - 1.0) / 2.0;
    let cy = cx;
    let r = cx - 2.0;
    for y in 0..S {
        for x in 0..S {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let inside = dx * dx + dy * dy <= r * r;
            let i = (y * S + x) * 4;
            if inside {
                rgba[i] = 0xE6; // #E67E22 orange
                rgba[i + 1] = 0x7E;
                rgba[i + 2] = 0x22;
                rgba[i + 3] = 0xFF;
            } else {
                rgba[i + 3] = 0x00; // transparent
            }
        }
    }
    tauri::image::Image::new_owned(rgba, S as u32, S as u32)
}

/// Creates the tray (status line + Quit). Returns the status MenuItem so the
/// daemon thread can update it per state. Menu events handled via on_menu_event.
fn build_tray(app: &AppHandle) -> tauri::Result<MenuItem<tauri::Wry>> {
    let status = MenuItem::with_id(app, "status", "Status: Idle", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&status, &PredefinedMenuItem::separator(app)?, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Local Dictation — hold Ctrl+Win to dictate");
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    } else {
        builder = builder.icon(fallback_tray_icon());
    }
    builder.build(app)?;
    Ok(status)
}

/// Shared app state: persisted settings + the settings window's save channel.
/// Managed by tauri via `.manage(AppState)`; daemon and commands read it.
pub struct AppState {
    pub settings: parking_lot::Mutex<DictationSettings>,
}

/// The daemon: hotkey hook + capture + whisper-cli subprocess + paste + overlay show/hide.
/// Runs on a dedicated std thread; tauri's main thread keeps the event loop alive.
fn run_daemon(
    app: AppHandle,
    overlay: WebviewWindow,
    tray_status: MenuItem<tauri::Wry>,
    state: Arc<AppState>,
) {
    // Subprocess path is primary (Vulkan via whisper-cli, see BUILD_WHISPER_CLI.md).
    // Warm in-process Whisper is kept as fallback but not required to start — the
    // per-utterance model reload tax is ~480ms (measured), far cheaper than the
    // 31s cold load that the old warm path tried to avoid.
    println!("checking whisper-cli and model (subprocess path) ...");
    let cli_path = find_whisper_cli_path();
    let model_path = find_whisper_model_path();
    if !cli_path.exists() {
        eprintln!(
            "whisper-cli not found at {} — build it per BUILD_WHISPER_CLI.md or place whisper-cli.exe next to transcribe.exe",
            cli_path.display()
        );
        std::process::exit(1);
    }
    if !model_path.exists() {
        eprintln!(
            "Whisper model not found: {} — check {}",
            model_path.display(),
            WHISPER_MODEL_PATH
        );
        std::process::exit(1);
    }
    println!("whisper-cli: {}  model: {}", cli_path.display(), model_path.display());

    // Install hotkey with the persisted combo.
    let (hotkey_tx, hotkey_rx) = mpsc::channel::<HotkeyEvent>();
    let combo = parse_combo(&state.settings.lock().hotkey).unwrap_or_default();
    if let Err(e) = start_hotkey(hotkey_tx, combo.clone()) {
        eprintln!("failed to start hotkey hook: {e:#}");
        return;
    }
    println!("hotkey active: {:?}", combo);

    // Console still available for `quit` (dev convenience).
    let app2 = app.clone();
    std::thread::spawn(move || {
        let mut line = String::new();
        while io::stdin().read_line(&mut line).is_ok() {
            if line.trim().eq_ignore_ascii_case("quit")
                || line.trim().eq_ignore_ascii_case("q")
                || line.trim().eq_ignore_ascii_case("exit")
            {
                app2.exit(0);
                break;
            }
            line.clear();
        }
    });

    let mut capture_stop: Option<Arc<AtomicBool>> = None;
    let mut capture_join: Option<std::thread::JoinHandle<Result<Vec<f32>>>> = None;
    // Window that had focus when the hotkey was pressed — restored before paste
    // so Ctrl+V lands in the app the user was typing in, not the overlay/Settings.
    let mut prev_foreground: Option<HWND> = None;

    loop {
        match hotkey_rx.try_recv() {
            Ok(HotkeyEvent::Start) => {
                if capture_stop.is_some() {
                    continue; // already recording; ignore double-press edge
                }
                // Capture focus BEFORE showing the overlay (which could steal it).
                prev_foreground = Some(unsafe { GetForegroundWindow() });
                println!("\n[REC] recording… (release hotkey to stop)");
                let _ = tray_status.set_text("Status: ● Recording");
                let _ = app.emit(STATUS_EVENT, "recording");
                let _ = overlay.show();
                let mic = state.settings.lock().mic_device_id.clone();
                let stop = Arc::new(AtomicBool::new(false));
                let stop_clone = Arc::clone(&stop);
                let join = std::thread::spawn(move || capture_until_stopped(stop_clone, mic));
                capture_stop = Some(stop);
                capture_join = Some(join);
            }
            Ok(HotkeyEvent::Stop) => {
                let Some(join) = capture_join.take() else {
                    continue; // no active capture — ignore spurious release
                };
                if let Some(stop) = capture_stop.take() {
                    stop.store(true, Ordering::Relaxed);
                }
                println!("[STOP] stopped — transcribing…");
                let _ = tray_status.set_text("Status: ⏳ Processing…");
                let _ = app.emit(STATUS_EVENT, "processing");

                let samples = match join.join().map_err(|_| anyhow::anyhow!("capture thread panicked")) {
                    Ok(Ok(s)) => s,
                    Ok(Err(e)) => {
                        eprintln!("capture failed: {e:#} — try again");
                        let _ = app.emit(STATUS_EVENT, "idle");
                        let _ = overlay.hide();
                        let _ = tray_status.set_text("Status: Idle");
                        continue;
                    }
                    Err(e) => {
                        eprintln!("capture thread panicked: {e}");
                        let _ = app.emit(STATUS_EVENT, "idle");
                        let _ = overlay.hide();
                        let _ = tray_status.set_text("Status: Idle");
                        continue;
                    }
                };

                // Language + initial prompt come from persisted settings.
                let settings = state.settings.lock().clone();
                let language = (settings.language != "auto").then(|| settings.language.clone());
                let initial_prompt = (!settings.initial_prompt.trim().is_empty())
                    .then_some(settings.initial_prompt.clone());

                let t0 = Instant::now();
                let raw = match transcribe_via_cli(
                    &samples,
                    language.as_deref(),
                    initial_prompt.as_deref(),
                ) {
                    Ok(t) => t,
                    Err(e) => {
                        eprintln!("transcribe failed: {e:#}");
                        let _ = app.emit(STATUS_EVENT, "idle");
                        let _ = overlay.hide();
                        let _ = tray_status.set_text("Status: Idle");
                        continue;
                    }
                };
                println!("Raw Whisper Output: \"{}\"", raw.trim());
                if raw.trim().is_empty() {
                    eprintln!("(empty transcript — try speaking louder/longer)");
                    let _ = app.emit(STATUS_EVENT, "idle");
                    let _ = overlay.hide();
                    let _ = tray_status.set_text("Status: Idle");
                    continue;
                }

                let cleaned = clean_text_regex(raw.trim());

                println!("\n--- Cleaned Output (whisper-cli, {:.2}s) ---", t0.elapsed().as_secs_f32());
                println!("{}", cleaned.trim());
                // Restore focus to the app that had it before the hotkey press —
                // otherwise Ctrl+V goes to the overlay/Settings window, not the cursor's app.
                if let Some(hwnd) = prev_foreground.take() {
                    unsafe {
                        SetForegroundWindow(hwnd);
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
                match inject_text(&cleaned) {
                    Ok(()) => println!("✓ pasted at cursor"),
                    Err(e) => eprintln!("paste failed: {e:#} — cleaned text was:\n{}", cleaned.trim()),
                }

                let _ = app.emit(STATUS_EVENT, "idle");
                let _ = overlay.hide();
                let _ = tray_status.set_text("Status: Idle");
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tauri commands — spec §7: settings bridge to the frontend
// ─────────────────────────────────────────────────────────────────────────────

/// Returns the current persisted settings (frontend Settings window).
#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> DictationSettings {
    state.settings.lock().clone()
}

/// Persists settings and applies the live-changable parts (hotkey, startup).
#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: DictationSettings) -> Result<(), String> {
    // Validate + normalize the hotkey before storing.
    let combo = parse_combo(&settings.hotkey).map_err(|e| e.to_string())?;
    set_combo(combo);

    // Apply launch-at-login toggle.
    if settings.launch_at_startup {
        startup::enable().map_err(|e| e.to_string())?;
    } else {
        let _ = startup::disable(); // ignore if not registered
    }

    *state.settings.lock() = settings.clone();
    settings.save().map_err(|e| e.to_string())?;
    Ok(())
}

/// Lists cpal input devices (for the Settings mic dropdown).
#[tauri::command]
fn get_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|d| d.name().ok())
        .collect::<Vec<String>>()
}

/// Quits the daemon from the Settings window.
#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// Enforces single-instance via a named OS mutex (spec §7). Returns false when
/// another copy is already running.
fn ensure_single_instance() -> bool {
    unsafe {
        let name: Vec<u16> = "Local\\LocalDictationDaemonMutex"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let handle = CreateMutexW(
            None,
            false,
            windows::core::PCWSTR(name.as_ptr()),
        )
        .expect("CreateMutexW failed");
        // HANDLE is Copy; the mutex lives for the process lifetime (no CloseHandle on drop).
        let _ = handle;
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn main() {
    // Test mode: run the Qwen cleaner directly on sample2 transcripts and exit.
    // Usage: transcribe --qwen-test "raw transcript..."
    if std::env::args().any(|a| a == "--qwen-test") {
        let inputs: Vec<String> = std::env::args().skip_while(|a| a != "--qwen-test").skip(1).collect();
        let inputs = if inputs.is_empty() {
            // Defaults matching sample2.wav transcripts from base.en / small.en / small
            vec![
                "How do you help me? How do you help me? How do you help me? How do you help me?".to_string(),
                "How do you sharpen these sharpens? How do you sharpen these sharpens?".to_string(),
                "How do you sharpen? How do you sharpen?".to_string(),
            ]
        } else {
            inputs
        };
        for raw in &inputs {
            println!("=== input  : {raw:?}");
            match qwen_cleanup::clean_text_qwen(raw) {
                Ok(cleaned) => println!("   Qwen   : {cleaned:?}"),
                Err(e) => println!("   Qwen err: {e:#}"),
            }
            println!();
        }
        std::process::exit(0);
    }

    // Single-instance enforcement first (spec §7: one daemon only).
    if !ensure_single_instance() {
        eprintln!("Local Dictation is already running — exiting.");
        std::process::exit(0);
    }

    // Load persisted settings once; shared with commands + daemon.
    let settings = DictationSettings::load();
    let state = Arc::new(AppState {
        settings: parking_lot::Mutex::new(settings),
    });
    let state_for_setup = Arc::clone(&state);

    tauri::Builder::default()
        .manage(state)
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "quit" {
                app.exit(0);
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            get_devices,
            quit_app
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let tray_status = build_tray(&handle).expect("failed to create tray");

            // `--minimized` (login autostart) hides the settings window at launch.
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(settings_window) = app.get_webview_window("settings") {
                    settings_window.hide().ok();
                }
            }

            let overlay = app
                .get_webview_window("overlay")
                .expect("overlay window missing from tauri.conf.json");

            let daemon_state = Arc::clone(&state_for_setup);
            std::thread::Builder::new()
                .name("dictation-daemon".into())
                .spawn(move || run_daemon(handle, overlay, tray_status, daemon_state))
                .expect("failed to spawn daemon thread");
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Loads 16kHz mono WAV and converts i16 -> f32 in [-1.0, 1.0].
/// Kept for tests/debug dumps — live path uses cpal+rubato, not hound (spec).
#[allow(dead_code)]
fn load_audio_samples(path: &Path) -> Result<Vec<f32>> {
    let mut reader = WavReader::open(path)
        .with_context(|| format!("failed to open WAV: {}", path.display()))?;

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

    let samples: Vec<f32> = reader
        .samples::<i16>()
        .map(|s| s.map(|v| v as f32 / 32768.0))
        .collect::<Result<Vec<_>, _>>()
        .context("failed to decode WAV samples")?;

    if samples.is_empty() {
        anyhow::bail!("audio file contains no samples: {}", path.display());
    }
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
