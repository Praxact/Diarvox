use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewWindow};
use windows::Win32::Foundation::{GetLastError, HWND, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

mod llm_cleanup; // kept on disk, not called in whisper-only test
#[allow(unused_imports)]
use llm_cleanup::clean_text_regex;

mod audio;
use audio::capture_until_stopped;

mod hotkey;
use hotkey::{parse_combo, set_combo, set_mode, start_hotkey, HotkeyEvent, HotkeyMode};

mod paste;
use paste::inject_text;

mod settings;
use settings::{DictationSettings, OverlayPosition};

mod startup;

mod whisper;
use whisper::find_whisper_cli_path;

mod history;
use history::HistoryEntry;

mod audio_decode;
mod workspace;
use workspace::{FileTranscriptionResult, TranscribeProgress};

// Tauri event emitted to the frontend overlay/settings on daemon state changes.
const STATUS_EVENT: &str = "dictation:status";
// Live mic level in [0,1] emitted at ~20Hz while recording (overlay wave meter).
const VOLUME_EVENT: &str = "dictation:volume";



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
    /// Most recent daemon failure, surfaced on the dashboard (cleared on success).
    pub last_error: parking_lot::Mutex<Option<LastError>>,
}

/// A daemon failure for the dashboard. Message only — never secrets or audio.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastError {
    pub message: String,
    pub at_unix_ms: i64,
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Records the most recent daemon failure (best-effort; never fails the caller).
fn set_last_error(state: &AppState, message: String) {
    *state.last_error.lock() = Some(LastError {
        message,
        at_unix_ms: now_unix_ms(),
    });
}

/// The daemon: hotkey hook + capture + whisper-cli subprocess + paste + overlay show/hide.
/// Runs on a dedicated std thread; tauri's main thread keeps the event loop alive.
fn run_daemon(
    app: AppHandle,
    overlay: WebviewWindow,
    tray_status: MenuItem<tauri::Wry>,
    state: Arc<AppState>,
) {
    // Provider-aware startup check — local needs whisper-cli + model file,
    // cloud needs the model name in allow-list and a key in the OS keychain.
    println!("checking whisper provider and model ...");
    let initial_provider = state.settings.lock().whisper_provider.clone();
    let initial_model = state.settings.lock().whisper_model.clone();
    if initial_provider == "local" {
        let cli_path = find_whisper_cli_path();
        let model_path = whisper::find_whisper_model_path_for_file(&initial_model);
        if !cli_path.exists() {
            eprintln!(
                "whisper-cli not found at {} — build it per BUILD_WHISPER_CLI.md or place whisper-cli.exe next to transcribe.exe",
                cli_path.display()
            );
            std::process::exit(1);
        }
        if !model_path.exists() {
            eprintln!(
                "Whisper model not found: {} — check models/{} (download it in Settings)",
                model_path.display(),
                initial_model
            );
            std::process::exit(1);
        }
        println!(
            "whisper provider: local  model: {}  cli: {}  key present: n/a (offline)",
            initial_model,
            cli_path.display()
        );
    } else {
        let key_present = whisper::get_api_key(&initial_provider).is_some();
        println!(
            "whisper provider: {}  model: {}  key present: {}",
            initial_provider, initial_model, key_present
        );
        if !key_present {
            eprintln!(
                "No API key for {} — set it in Settings → Whisper provider",
                initial_provider
            );
        }
    }

    // Install hotkey with the persisted combo + press behavior.
    let (hotkey_tx, hotkey_rx) = mpsc::channel::<HotkeyEvent>();
    let combo = parse_combo(&state.settings.lock().hotkey).unwrap_or_default();
    let mode = HotkeyMode::parse(&state.settings.lock().hotkey_mode);
    if let Err(e) = start_hotkey(hotkey_tx, combo.clone(), mode) {
        eprintln!("failed to start hotkey hook: {e:#}");
        return;
    }
    println!("hotkey active: {:?} (mode: {:?})", combo, mode);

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
                let app_for_volume = app.clone();
                let join = std::thread::spawn(move || {
                    capture_until_stopped(stop_clone, mic, |level| {
                        let _ = app_for_volume.emit(VOLUME_EVENT, level);
                    })
                });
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
                        set_last_error(&state, format!("capture failed: {e:#}"));
                        let _ = app.emit(STATUS_EVENT, "idle");
                        let _ = overlay.hide();
                        let _ = tray_status.set_text("Status: Idle");
                        continue;
                    }
                    Err(e) => {
                        eprintln!("capture thread panicked: {e}");
                        set_last_error(&state, format!("capture thread panicked: {e}"));
                        let _ = app.emit(STATUS_EVENT, "idle");
                        let _ = overlay.hide();
                        let _ = tray_status.set_text("Status: Idle");
                        continue;
                    }
                };

                // Provider + model + initial prompt come from persisted settings per utterance.
                // Language is auto-detected: no `-l` hint (local) and no `language`
                // form field (cloud), so Whisper detects per utterance.
                let settings = state.settings.lock().clone();
                let initial_prompt = (!settings.initial_prompt.trim().is_empty())
                    .then_some(settings.initial_prompt.clone());
                let model_file = settings.whisper_model.clone();
                let provider = settings.whisper_provider.clone();

                let t0 = Instant::now();
                let raw = match (|| -> anyhow::Result<String> {
                    let p = whisper::provider_for(&provider, &model_file)?;
                    p.transcribe(&samples, None, initial_prompt.as_deref())
                })() {
                    Ok(t) => t,
                    Err(e) => {
                        eprintln!("transcribe failed: {e:#}");
                        set_last_error(&state, format!("transcribe failed: {e:#}"));
                        let _ = history::append(HistoryEntry {
                            at_unix_ms: now_unix_ms(),
                            provider: provider.clone(),
                            model: model_file.clone(),
                            audio_secs: samples.len() as f32 / 16000.0,
                            latency_ms: t0.elapsed().as_millis() as u64,
                            chars: 0,
                            transcript: String::new(),
                            ok: false,
                        });
                        let _ = app.emit(STATUS_EVENT, "idle");
                        let _ = overlay.hide();
                        let _ = tray_status.set_text("Status: Idle");
                        continue;
                    }
                };
                println!("Raw Whisper Output: \"{}\"", raw.trim());
                if raw.trim().is_empty() {
                    eprintln!("(empty transcript — try speaking louder/longer)");
                    set_last_error(
                        &state,
                        "(empty transcript — try speaking louder/longer)".to_string(),
                    );
                    let _ = app.emit(STATUS_EVENT, "idle");
                    let _ = overlay.hide();
                    let _ = tray_status.set_text("Status: Idle");
                    continue;
                }

                // whisper-only test: bypass llm_cleanup, use raw whisper output directly
                let cleaned = raw.trim().to_string();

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
                    Ok(()) => {
                        println!("✓ pasted at cursor");
                        *state.last_error.lock() = None;
                        let _ = history::append(HistoryEntry {
                            at_unix_ms: now_unix_ms(),
                            provider: provider.clone(),
                            model: model_file.clone(),
                            audio_secs: samples.len() as f32 / 16000.0,
                            latency_ms: t0.elapsed().as_millis() as u64,
                            chars: cleaned.chars().count(),
                            transcript: cleaned.clone(),
                            ok: true,
                        });
                    }
                    Err(e) => {
                        eprintln!("paste failed: {e:#} — cleaned text was:\n{}", cleaned.trim());
                        set_last_error(&state, format!("paste failed: {e:#}"));
                    }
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
fn get_settings(state: State<'_, Arc<AppState>>) -> DictationSettings {
    state.settings.lock().clone()
}

/// Persists settings and applies the live-changable parts (hotkey, startup).
#[tauri::command]
fn save_settings(
    state: State<'_, Arc<AppState>>,
    mut settings: DictationSettings,
) -> Result<DictationSettings, String> {
    // Validate + normalize the hotkey before storing.
    let combo = parse_combo(&settings.hotkey).map_err(|e| e.to_string())?;
    {
        let mut stored_settings = state.settings.lock();
        settings.overlay_position = stored_settings.overlay_position;
        settings.save().map_err(|e| e.to_string())?;
        *stored_settings = settings.clone();
    }
    set_combo(combo);
    set_mode(HotkeyMode::parse(&settings.hotkey_mode));

    // Apply launch-at-login toggle.
    if settings.launch_at_startup {
        if let Err(error) = startup::enable() {
            eprintln!("failed to enable launch at startup: {error:#}");
        }
    } else {
        let _ = startup::disable(); // ignore if not registered
    }

    Ok(settings)
}

#[tauri::command]
fn save_overlay_position(
    state: State<'_, Arc<AppState>>,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let mut settings = state.settings.lock();
    settings.overlay_position = Some(OverlayPosition { x, y });
    settings.save().map_err(|e| e.to_string())
}

/// Aggregated readiness snapshot for the dashboard (no secrets — key presence only).
#[derive(Debug, Clone, Serialize)]
pub struct HealthSnapshot {
    pub provider: String,
    pub model: String,
    pub model_downloaded: bool,
    pub mic: Option<String>,
    pub key_present: bool,
    pub cli_present: bool,
    pub hotkey: String,
    pub hotkey_mode: String,
}

#[tauri::command]
fn get_health(state: State<'_, Arc<AppState>>) -> HealthSnapshot {
    let settings = state.settings.lock().clone();
    let local = settings.whisper_provider == "local";
    HealthSnapshot {
        provider: settings.whisper_provider.clone(),
        model: settings.whisper_model.clone(),
        model_downloaded: if local {
            whisper::find_whisper_model_path_for_file(&settings.whisper_model).exists()
        } else {
            true
        },
        mic: settings.mic_device_id.clone(),
        key_present: if local {
            // Local needs no key; the dashboard shows n/a for it.
            false
        } else {
            whisper::get_api_key(&settings.whisper_provider).is_some()
        },
        cli_present: find_whisper_cli_path().exists(),
        hotkey: settings.hotkey.clone(),
        hotkey_mode: settings.hotkey_mode.clone(),
    }
}

/// Most recent daemon failure for the dashboard (`None` = all clear).
#[tauri::command]
fn get_last_error(state: State<'_, Arc<AppState>>) -> Option<LastError> {
    state.last_error.lock().clone()
}

/// Utterance history, newest first, for the dashboard.
#[tauri::command]
fn list_history() -> Vec<HistoryEntry> {
    let mut entries = history::load();
    entries.sort_by(|a, b| b.at_unix_ms.cmp(&a.at_unix_ms));
    entries
}

/// Clears the utterance history file.
#[tauri::command]
fn clear_history() -> Result<(), String> {
    history::clear().map_err(|e| e.to_string())
}

/// Copies text to the OS clipboard (history Copy button — no focus games,
/// unlike pasting, so it always lands exactly where Ctrl+V goes next).
#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_text(text))
        .map_err(|e| e.to_string())
}



/// Result of a dashboard test dictation (3s capture, transcribed, never pasted).
#[derive(Debug, Clone, Serialize)]
pub struct TestDictationResult {
    pub transcript: String,
    pub latency_ms: u64,
}

/// Records ~3s on the configured mic and transcribes without pasting,
/// touching nothing else: no overlay, tray, or clipboard changes.
#[tauri::command]
async fn test_dictation(
    state: State<'_, Arc<AppState>>,
) -> Result<TestDictationResult, String> {
    let settings = state.settings.lock().clone();
    let mic = settings.mic_device_id.clone();
    let initial_prompt = (!settings.initial_prompt.trim().is_empty())
        .then_some(settings.initial_prompt.clone());
    let model_file = settings.whisper_model.clone();
    let provider = settings.whisper_provider.clone();
    let (transcript, latency_ms) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(String, u64)> {
            let stop = Arc::new(AtomicBool::new(false));
            let stopper = Arc::clone(&stop);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                stopper.store(true, Ordering::Relaxed);
            });
            let t0 = Instant::now();
            let samples = capture_until_stopped(stop, mic, |_| {})?;
            let p = whisper::provider_for(&provider, &model_file)?;
            let transcript = p.transcribe(&samples, None, initial_prompt.as_deref())?;
            Ok((transcript.trim().to_string(), t0.elapsed().as_millis() as u64))
        })
        .await
        .map_err(|e| format!("test task failed: {e}"))?
        .map_err(|e| e.to_string())?;
    Ok(TestDictationResult {
        transcript,
        latency_ms,
    })
}

/// Transcribes an audio file from disk (Workspace page), reusing the
/// configured provider/model/prompt. Long files are chunked so progress is
/// real and each Whisper call stays in budget. Never pastes, never touches
/// the mic. History append is best-effort and never fails the transcription.
#[tauri::command]
async fn transcribe_audio_file(
    window: tauri::Window,
    state: State<'_, Arc<AppState>>,
    path: String,
) -> Result<FileTranscriptionResult, String> {
    audio_decode::validate_audio_file(std::path::Path::new(&path))
        .map_err(|e| e.to_string())?;

    let settings = state.settings.lock().clone();
    let provider_name = settings.whisper_provider.clone();
    let model_file = settings.whisper_model.clone();
    // Cloned for the history entry below; the originals move into the task.
    let history_provider = provider_name.clone();
    let history_model = model_file.clone();
    let initial_prompt = (!settings.initial_prompt.trim().is_empty())
        .then_some(settings.initial_prompt.clone());
    let job_id = format!(
        "file-{}-{}",
        std::path::Path::new(&path)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("audio"),
        now_unix_ms()
    );

    let (transcript, audio_secs, latency_ms) =
        tokio::task::spawn_blocking(move || -> anyhow::Result<(String, f32, u64)> {
            let t0 = Instant::now();
            let (samples, _) =
                audio_decode::decode_to_16k_mono(std::path::Path::new(&path))?;
            let chunks = workspace::chunk_samples(&samples, workspace::CHUNK_SECS);
            let total = chunks.len();
            let provider = whisper::provider_for(&provider_name, &model_file)?;
            let mut parts: Vec<String> = Vec::with_capacity(total);
            for (index, chunk) in chunks.iter().enumerate() {
                let _ = window.emit(
                    "workspace:transcribe-progress",
                    TranscribeProgress {
                        job_id: job_id.clone(),
                        chunk: index + 1,
                        chunks: total,
                        status: "transcribing".to_string(),
                    },
                );
                parts.push(provider.transcribe(chunk, None, initial_prompt.as_deref())?);
            }
            let _ = window.emit(
                "workspace:transcribe-progress",
                TranscribeProgress {
                    job_id: job_id.clone(),
                    chunk: total,
                    chunks: total,
                    status: "done".to_string(),
                },
            );
            let transcript = workspace::join_transcripts(&parts);
            let audio_secs = samples.len() as f32 / workspace::SAMPLE_RATE as f32;
            Ok((transcript, audio_secs, t0.elapsed().as_millis() as u64))
        })
        .await
        .map_err(|e| format!("transcription task failed: {e}"))?
        .map_err(|e| e.to_string())?;

    let chars = transcript.chars().count();
    let entry = HistoryEntry {
        at_unix_ms: now_unix_ms(),
        provider: history_provider,
        model: history_model,
        audio_secs,
        latency_ms,
        chars,
        transcript: transcript.clone(),
        ok: !transcript.is_empty(),
    };
    if let Err(error) = history::append(entry) {
        eprintln!("workspace: history append failed: {error:#}");
    }

    Ok(FileTranscriptionResult {
        transcript,
        audio_secs,
        latency_ms,
        chars,
    })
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

/// Lists allow-listed Whisper models with download status.
#[tauri::command]
fn list_whisper_models() -> Vec<whisper::WhisperModelInfo> {
    whisper::list_available_models()
}

/// Downloads a Whisper model from HF with progress events.
/// Emits `whisper:download-progress` with `{file, downloaded, total}`.
#[tauri::command]
async fn download_whisper_model(
    window: tauri::Window,
    file: String,
) -> Result<(), String> {
    use futures_util::StreamExt;
    use std::io::Write;

    if !whisper::is_allowed_model(&file) {
        return Err(format!("Model not in allow-list: {file}"));
    }

    // Resolve HF URL — distil models live in a different repo with a different filename
    let (repo, hf_file) = if file == "ggml-distil-small.en.bin" {
        ("distil-whisper/distil-small.en", "ggml-small-32-2.en.bin")
    } else if file == "ggml-distil-medium.en.bin" {
        ("distil-whisper/distil-medium.en", "ggml-medium-32-2.en.bin")
    } else {
        ("ggerganov/whisper.cpp", file.as_str())
    };

    // Only allow HF hosts (SEC-001)
    let url = format!("https://huggingface.co/{repo}/resolve/main/{hf_file}");
    if !url.starts_with("https://huggingface.co/") {
        return Err("Invalid download URL".into());
    }

    let dest = whisper::find_whisper_model_path_for_file(&file);
    // Ensure models/ dir exists — walk up from dest to find repo root, or use dest's parent
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("bin.tmp");

    let client = reqwest::Client::new();
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);

    let mut file_out =
        std::fs::File::create(&tmp).map_err(|e| format!("Failed to create tmp file: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        file_out.write_all(&chunk).map_err(|e| e.to_string())?;
        downloaded += chunk.len() as u64;
        let _ = window.emit(
            "whisper:download-progress",
            serde_json::json!({ "file": file, "downloaded": downloaded, "total": total }),
        );
    }
    drop(file_out);
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&tmp, &dest)
        .map_err(|e| format!("Failed to move file into place: {e}"))?;
    let _ = window.emit(
        "whisper:download-progress",
        serde_json::json!({ "file": file, "downloaded": downloaded, "total": total }),
    );
    Ok(())
}

/// Returns whether a key is stored for the provider (never returns the key itself).
#[tauri::command]
fn get_api_key_status(provider: String) -> bool {
    whisper::get_api_key(&provider).is_some()
}

/// Stores or deletes an API key in the OS keychain. Empty `key` deletes.
#[tauri::command]
fn set_api_key(provider: String, key: String) -> Result<(), String> {
    whisper::set_api_key(&provider, &key).map_err(|e| e.to_string())
}

/// Probes the provider with a tiny silent WAV to validate the key. Emits `whisper:key-test-result`.
#[tauri::command]
async fn test_whisper_key(window: tauri::Window, state: State<'_, Arc<AppState>>, provider: String) -> Result<(), String> {
    let key = whisper::get_api_key(&provider).ok_or_else(|| format!("No API key for {provider} — set it first"))?;
    let samples = vec![0.0f32; 8000];
    // Use the model the user actually selected in Settings (falls back to provider default if empty/invalid)
    let model_from_settings = state.settings.lock().whisper_model.clone();
    let model = if whisper::cloud_model_allowed(&model_from_settings) {
        model_from_settings
    } else {
        match provider.as_str() {
            "groq" => "whisper-large-v3",
            "openai" => "whisper-1",
            "openrouter" => "openai/whisper-large-v3",
            _ => return Err(format!("Unknown provider: {provider}")),
        }
        .to_string()
    };
    let provider_for_task = provider.clone();
    let result = tokio::task::spawn_blocking(move || {
        let p: Box<dyn whisper::WhisperProvider> = match provider_for_task.as_str() {
            "groq" => Box::new(whisper::GroqProvider { model: model.to_string(), api_key: key }),
            "openai" => Box::new(whisper::OpenAIProvider { model: model.to_string(), api_key: key }),
            "openrouter" => Box::new(whisper::OpenRouterProvider { model: model.to_string(), api_key: key }),
            _ => return Err(anyhow::anyhow!("Unknown provider")),
        };
        p.transcribe(&samples, None, None)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string());

    match result {
        Ok(_) => {
            let _ = window.emit("whisper:key-test-result", serde_json::json!({ "provider": provider, "ok": true }));
            Ok(())
        }
        Err(e) => {
            let msg = e.to_string();
            let _ = window.emit("whisper:key-test-result", serde_json::json!({ "provider": provider, "ok": false, "error": msg }));
            Err(msg)
        }
    }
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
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
            match llm_cleanup::clean_text_llm(raw) {
                Ok(cleaned) => println!("   LLM   : {cleaned:?}"),
                Err(e) => println!("   LLM err: {e:#}"),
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
        last_error: parking_lot::Mutex::new(None),
    });
    let state_for_setup = Arc::clone(&state);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "quit" {
                app.exit(0);
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            save_overlay_position,
            get_devices,
            list_whisper_models,
            download_whisper_model,
            get_api_key_status,
            set_api_key,
            test_whisper_key,
            get_health,
            get_last_error,
            test_dictation,
            transcribe_audio_file,
            list_history,
            clear_history,
            copy_text,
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

            if let Some(position) = state_for_setup.settings.lock().overlay_position {
                if let Err(error) = overlay.set_position(PhysicalPosition::new(position.x, position.y)) {
                    eprintln!("failed to restore overlay position: {error:#}");
                }
            }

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

