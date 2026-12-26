use crate::audio::{
    capture_until_stopped, capture_until_stopped_with_echo_cancellation, CapturedAudio,
};
use crate::history;
use crate::history::HistoryEntry;
use crate::hotkey::{parse_combo, start_hotkey, HotkeyEvent, HotkeyMode};
use crate::llm;
use crate::now_unix_ms;
use crate::paste::inject_text;
use crate::whisper;
use crate::whisper::find_whisper_cli_path;
use crate::AppState;
use crate::LastError;
use anyhow::Result;
use std::io;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, WebviewWindow};
// Tauri event emitted to the frontend overlay/settings on daemon state changes.
const STATUS_EVENT: &str = "dictation:status";
// Live mic level in [0,1] emitted at ~20Hz while recording (overlay wave meter).
const VOLUME_EVENT: &str = "dictation:volume";

// ─────────────────────────────────────────────────────────────────────────────

/// Records the most recent daemon failure (best-effort; never fails the caller).
fn set_last_error(state: &AppState, message: String) {
    *state.last_error.lock() = Some(LastError {
        message,
        at_unix_ms: now_unix_ms(),
    });
}

/// Mirrors listener state into the Settings-facing error slot. A `Start` proves
/// the listener is working again, so it clears the previous failure.
fn record_hotkey_event(hotkey_error: &parking_lot::Mutex<Option<String>>, event: HotkeyEvent) {
    match event {
        HotkeyEvent::Start => *hotkey_error.lock() = None,
        HotkeyEvent::Error(error) => *hotkey_error.lock() = Some(error.message().to_string()),
        HotkeyEvent::Stop => {}
    }
}

/// The daemon: hotkey hook + capture + whisper-cli subprocess + paste + overlay show/hide.
/// Runs on a dedicated std thread; tauri's main thread keeps the event loop alive.
pub(crate) fn run_daemon(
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
                "whisper-cli not found at {} — build it per BUILD_WHISPER_CLI.md or place it next to the app executable",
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
        let key_present =
            crate::provider_keys::has_provider_key(&initial_provider).unwrap_or_else(|error| {
                eprintln!("Failed to check the saved API key: {error}");
                false
            });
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
        let message = format!("hotkey unavailable: {e:#}");
        *state.hotkey_error.lock() = Some(message.clone());
        set_last_error(&state, message);
        let _ = tray_status.set_text("Status: Hotkey error");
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
    let mut capture_join: Option<std::thread::JoinHandle<Result<CapturedAudio>>> = None;
    // Window that had focus when the hotkey was pressed — restored before paste
    // so the shortcut lands in the app the user was typing in, not the overlay.
    let mut prev_foreground: Option<crate::platform::ForegroundWindow> = None;

    loop {
        match hotkey_rx.try_recv() {
            Ok(HotkeyEvent::Start) => {
                record_hotkey_event(&state.hotkey_error, HotkeyEvent::Start);
                if capture_stop.is_some() {
                    continue; // already recording; ignore double-press edge
                }
                // Capture focus BEFORE showing the overlay (which could steal it).
                prev_foreground = crate::platform::current_foreground();
                println!("\n[REC] recording… (release hotkey to stop)");
                let _ = tray_status.set_text("Status: ● Recording");
                let _ = app.emit(STATUS_EVENT, "recording");
                let _ = overlay.show();
                let (mic, echo_cancellation) = {
                    let settings = state.settings.lock();
                    (
                        settings.mic_device_id.clone(),
                        settings.dictation_echo_cancellation,
                    )
                };
                let stop = Arc::new(AtomicBool::new(false));
                let stop_clone = Arc::clone(&stop);
                let app_for_volume = app.clone();
                let join = std::thread::spawn(move || {
                    let on_level = |level| {
                        let _ = app_for_volume.emit(VOLUME_EVENT, level);
                    };
                    if echo_cancellation {
                        println!("[AEC] enabled");
                        capture_until_stopped_with_echo_cancellation(stop_clone, mic, on_level)
                    } else {
                        println!("[AEC] disabled");
                        capture_until_stopped(stop_clone, mic, on_level)
                    }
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

                let captured = match join
                    .join()
                    .map_err(|_| anyhow::anyhow!("capture thread panicked"))
                {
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
                if !captured.should_transcribe() {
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
                let samples = captured.samples;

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
                    let p =
                        whisper::provider_for(&provider, &model_file, state.local_gpu_allowed())?;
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
                            source: "dictation".into(),
                            channel_count: 0,
                            speaker_count: 0,
                            consent_ack: false,
                            recording_id: None,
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

                let cleanup = llm::clean_or_raw(raw.trim(), &settings);
                if let Some(warning) = &cleanup.warning {
                    // Provider response bodies are untrusted: log only the prefix.
                    eprintln!("llm cleanup skipped: {}", llm::loggable_warning(warning));
                }
                let cleaned = cleanup.text;

                println!(
                    "\n--- Cleaned Output (whisper-cli, {:.2}s) ---",
                    t0.elapsed().as_secs_f32()
                );
                println!("{}", cleaned.trim());
                // Restore focus to the app that had it before the hotkey press —
                // otherwise Ctrl+V goes to the overlay/Settings window, not the cursor's app.
                if let Some(window) = prev_foreground.take() {
                    crate::platform::restore_foreground(window);
                    std::thread::sleep(Duration::from_millis(80));
                }
                let restore_clipboard = state.settings.lock().restore_clipboard;
                match inject_text(&cleaned, restore_clipboard) {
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
                            source: "dictation".into(),
                            channel_count: 0,
                            speaker_count: 0,
                            consent_ack: false,
                            recording_id: None,
                        });
                    }
                    Err(e) => {
                        eprintln!(
                            "paste failed: {e:#} — cleaned text was:\n{}",
                            cleaned.trim()
                        );
                        set_last_error(&state, format!("paste failed: {e:#}"));
                    }
                }

                let _ = app.emit(STATUS_EVENT, "idle");
                let _ = overlay.hide();
                let _ = tray_status.set_text("Status: Idle");
            }
            Ok(HotkeyEvent::Error(error)) => {
                eprintln!("hotkey listener error: {error:?}");
                record_hotkey_event(&state.hotkey_error, HotkeyEvent::Error(error));
                set_last_error(&state, error.message().to_string());
                let _ = tray_status.set_text("Status: Hotkey error");
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey::HotkeyError;
    use parking_lot::Mutex;

    #[test]
    fn hotkey_error_should_clear_when_start_arrives() {
        let hotkey_error = Mutex::new(Some("hotkey unavailable".into()));

        record_hotkey_event(&hotkey_error, HotkeyEvent::Start);

        assert!(hotkey_error.lock().is_none());
    }

    #[test]
    fn hotkey_error_should_store_the_actionable_listener_message() {
        let hotkey_error = Mutex::new(None);

        record_hotkey_event(
            &hotkey_error,
            HotkeyEvent::Error(HotkeyError::PermissionDenied),
        );

        let message = hotkey_error.lock().clone().expect("error recorded");
        assert!(message.contains("input group"));
    }
}
