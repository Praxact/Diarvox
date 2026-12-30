use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition};

mod audio;
mod hotkey;

mod paste;
mod platform;

mod settings;
use settings::DictationSettings;

mod provider_keys;

mod startup;

mod llm;
mod rig_support;

mod whisper;

mod history;
mod migration;
mod recordings;

mod audio_decode;
mod commands;
mod daemon;
mod meeting;
mod nemotron;
mod temp_guard;
mod update;
mod workspace;

// Tauri shell — spec §3.5 / Step 6
// ─────────────────────────────────────────────────────────────────────────────

/// The tray icon: your own Diarvox mark, pre-rendered at tray size.
///
/// `icons/tray.png` is extracted verbatim from the 32x32 entry of
/// `icons/icon.ico`, so it is the same artwork as the app/taskbar icon — not a
/// redraw. Rendering the 256x256 `icon.png` here instead made Windows downscale
/// 8-16x, which smeared the waveform; a native 32px copy keeps it crisp.
fn tray_icon() -> tauri::image::Image<'static> {
    // `tray.png` is embedded at compile time, so a decode failure means the asset
    // is corrupt rather than missing. `default_window_icon` is not a usable
    // fallback here: it borrows from the `AppHandle`, and the tray outlives it.
    tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png")).unwrap_or_else(|error| {
        eprintln!("failed to decode tray.png: {error}");
        // Flat brand plate, so the tray is never iconless.
        tauri::image::Image::new_owned([0x0B, 0x0E, 0x0B, 0xFF].repeat(32 * 32), 32, 32)
    })
}

/// Tooltip text reflecting the configured hotkey + press behavior.
pub(crate) fn tray_tooltip_text(hotkey: &str, hotkey_mode: &str) -> String {
    if hotkey_mode == "toggle" {
        format!("Diarvox — press {hotkey} to dictate")
    } else {
        format!("Diarvox — hold {hotkey} to dictate")
    }
}

/// Pushes the current hotkey/mode from settings onto the tray tooltip.
/// Best-effort: logs and continues when the tray is unavailable.
pub(crate) fn refresh_tray_tooltip(app: &AppHandle) {
    let (hotkey, mode) = {
        let state: tauri::State<Arc<AppState>> = app.state();
        let settings = state.settings.lock();
        (settings.hotkey.clone(), settings.hotkey_mode.clone())
    };
    set_tray_tooltip(app, &tray_tooltip_text(&hotkey, &mode));
}

/// Sets the tray tooltip verbatim. Meeting capture uses this to show a
/// recording indicator; `refresh_tray_tooltip` restores the hotkey hint.
pub(crate) fn set_tray_tooltip(app: &AppHandle, text: &str) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        if let Err(error) = tray.set_tooltip(Some(text)) {
            eprintln!("failed to update tray tooltip: {error:#}");
        }
    }
}

/// Brings the settings window forward from the tray.
///
/// The window is created hidden by `--minimized` autostart and hidden again on
/// close, so the tray icon is the only way back: it must un-hide, un-minimize
/// and focus. `show` is a no-op on a minimized window, hence the ordering.
fn show_settings_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("settings") else {
        return;
    };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

/// Creates the tray (status line + Quit). Returns the status MenuItem so the
/// daemon thread can update it per state. Menu events handled via on_menu_event.
fn build_tray(app: &AppHandle) -> tauri::Result<MenuItem<tauri::Wry>> {
    let status = MenuItem::with_id(app, "status", "Status: Idle", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&status, &PredefinedMenuItem::separator(app)?, &quit])?;

    TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Diarvox — hold Ctrl+Alt to dictate")
        .icon(tray_icon())
        // Without this, a left click pops the context menu instead of emitting a
        // Click event, so the window could never be opened from the tray. The
        // menu stays reachable on right click.
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_settings_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(status)
}

/// Shared app state: persisted settings + the settings window's save channel.
/// Managed by tauri via `.manage(AppState)`; daemon and commands read it.
pub struct AppState {
    pub settings: parking_lot::Mutex<DictationSettings>,
    /// Most recent daemon failure, surfaced on the dashboard (cleared on success).
    pub last_error: parking_lot::Mutex<Option<LastError>>,
    /// Listener failure that blocks the hotkey, surfaced in Settings. Cleared
    /// by the next successful `HotkeyEvent::Start`.
    pub hotkey_error: parking_lot::Mutex<Option<String>>,
    /// GPU self-test verdict for this run: None = probe pending (CPU-safe
    /// default applies), Some(ok) = probe completed or cached verdict loaded.
    pub gpu_verified: parking_lot::Mutex<Option<bool>>,
    /// The one active meeting session, if any (TASK-009).
    pub(crate) meeting: parking_lot::Mutex<Option<meeting::ActiveMeeting>>,
    /// Set while a Models-page local model test is running, so a second
    /// concurrent run is rejected instead of loading a second copy of the model.
    pub(crate) model_test_running: AtomicBool,
}

impl AppState {
    /// Whether local transcription may use the GPU path. Fail-closed:
    /// unknown/pending/failed verification all resolve to CPU, unless the
    /// user explicitly forced `"gpu"` in settings (their override wins, and
    /// the UI warns when the self-test disagrees).
    pub(crate) fn local_gpu_allowed(&self) -> bool {
        let compute = self.settings.lock().compute.clone();
        match compute.as_str() {
            "cpu" => false,
            "gpu" => {
                if !self.gpu_verified.lock().unwrap_or(false) {
                    eprintln!("compute override: GPU forced although self-test did not pass");
                }
                true
            }
            _ => (*self.gpu_verified.lock()).unwrap_or(false),
        }
    }
}

/// A daemon failure for the dashboard. Message only — never secrets or audio.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastError {
    pub message: String,
    pub at_unix_ms: i64,
}

pub(crate) fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Single-instance enforcement first (spec §7: one daemon only).
    if !platform::ensure_single_instance() {
        eprintln!("Diarvox is already running — exiting.");
        std::process::exit(0);
    }

    // Copy pre-rename data forward. Best-effort and before settings are loaded.
    migration::migrate_legacy_data();

    // Load persisted settings once; shared with commands + daemon.
    let settings = DictationSettings::load();

    // The pre-rename build registered autostart under the old name. Re-register
    // it for Diarvox before deleting the old value so the user's preference
    // survives the rename.
    if settings.launch_at_startup {
        if let Err(error) = startup::enable() {
            eprintln!("failed to restore launch at startup: {error:#}");
        } else {
            startup::remove_legacy();
        }
    } else {
        startup::remove_legacy();
    }
    let state = Arc::new(AppState {
        settings: parking_lot::Mutex::new(settings),
        last_error: parking_lot::Mutex::new(None),
        hotkey_error: parking_lot::Mutex::new(None),
        // Fail-closed: stays None (→ CPU) until the background probe thread
        // below records a verdict.
        gpu_verified: parking_lot::Mutex::new(None),
        meeting: parking_lot::Mutex::new(None),
        model_test_running: AtomicBool::new(false),
    });
    let state_for_setup = Arc::clone(&state);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "quit" {
                app.exit(0);
            }
        })
        // Closing the settings window hides it instead of destroying it, so the
        // app stays resident in the tray (dictation must keep running) and the
        // tray icon can reopen the window. `app.exit` requests the exit directly
        // via the runtime, so Quit still tears down normally.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "settings" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::save_overlay_position,
            commands::system::get_devices,
            commands::models::list_whisper_models,
            commands::models::list_cloud_stt_models,
            commands::models::download_whisper_model,
            commands::models::delete_whisper_model,
            commands::models::test_local_model,
            commands::models::download_diarization_model,
            commands::models::diarization_model_status,
            commands::models::diarization_supported,
            commands::models::speaker_label_availability,
            commands::keys::get_api_key_status,
            commands::keys::set_api_key,
            commands::keys::test_whisper_key,
            commands::llm::list_llm_providers,
            commands::llm::list_llm_models,
            commands::llm::refresh_llm_provider_catalog,
            commands::llm::get_llm_key_status,
            commands::llm::set_llm_key,
            commands::llm::test_llm_cleanup,
            commands::status::get_health,
            commands::status::recalibrate_host,
            commands::status::get_last_error,
            commands::dictation::test_dictation,
            commands::dictation::transcribe_samples,
            commands::workspace::transcribe_audio_file,
            commands::workspace::transcribe_audio_url,
            commands::workspace::relabel_transcription,
            commands::meeting::meeting_start,
            commands::meeting::meeting_stop,
            commands::meeting::meeting_cancel,
            commands::meeting::meeting_status,
            commands::history::list_history,
            commands::history::clear_history,
            commands::recordings::recording_path,
            commands::system::copy_text,
            commands::system::quit_app,
            commands::update::check_for_update
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let recordings_dir = recordings::dir().map_err(|error| error.to_string())?;
            app.asset_protocol_scope()
                .allow_directory(&recordings_dir, false)?;
            // Installed layout: sidecars live in the resource dir. Dev layout
            // has no resources, so resolution falls back to exe-adjacent/vendor.
            if let Ok(dir) = handle.path().resource_dir() {
                whisper::set_resource_dir(dir);
            }
            let tray_status = build_tray(&handle).expect("failed to create tray");
            refresh_tray_tooltip(&handle);

            // `--minimized` (login autostart) hides the settings window at launch.
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(settings_window) = app.get_webview_window("settings") {
                    settings_window.hide().ok();
                }
            }

            // A second launch asks this process to surface settings, which is
            // also the fallback when a desktop hides AppIndicator tray icons.
            let instance_handle = handle.clone();
            platform::start_single_instance_listener(move || {
                show_settings_window(&instance_handle);
            });

            let overlay = app
                .get_webview_window("overlay")
                .expect("overlay window missing from tauri.conf.json");

            #[cfg(target_os = "linux")]
            {
                use gtk::prelude::WidgetExt;

                let (width, height) = app
                    .config()
                    .app
                    .windows
                    .iter()
                    .find(|window| window.label == "overlay")
                    .map(|window| {
                        (
                            window.width.round() as i32,
                            window.height.round() as i32,
                        )
                    })
                    .expect("overlay window missing from tauri.conf.json");

                // WORKAROUND(tauri-apps/tao#561): GTK forces non-resizable
                // windows to ~200px, turning the 140x40 overlay into a square.
                // Pin the webview size request to the configured overlay size.
                if let Err(error) = overlay.with_webview(move |webview| {
                    webview.inner().set_size_request(width, height);
                }) {
                    eprintln!("failed to pin Linux overlay size: {error:#}");
                }
            }

            if let Some(position) = state_for_setup.settings.lock().overlay_position {
                if let Err(error) = overlay.set_position(PhysicalPosition::new(position.x, position.y)) {
                    eprintln!("failed to restore overlay position: {error:#}");
                }
            }

            let daemon_state = Arc::clone(&state_for_setup);
            std::thread::Builder::new()
                .name("dictation-daemon".into())
                .spawn(move || daemon::run_daemon(handle, overlay, tray_status, daemon_state))
                .expect("failed to spawn daemon thread");

            // GPU self-test canary (background, non-blocking): reuse a cached
            // verdict when the whisper binary is unchanged, otherwise
            // transcribe the embedded probe clip on the GPU path. Until a
            // verdict lands, local transcription defaults to CPU (safe).
            let probe_state = Arc::clone(&state_for_setup);
            std::thread::Builder::new()
                .name("gpu-probe".into())
                .spawn(move || {
                    let version = whisper::whisper_cli_version();
                    let cached: Option<(bool, crate::settings::GpuProbeMode)> = {
                        let settings = probe_state.settings.lock();
                        if !version.is_empty()
                            && version != "unknown"
                            && settings.gpu_probe.whisper_version == version
                            && settings.gpu_probe.probe_rev == whisper::GPU_PROBE_REV
                        {
                            Some((
                                settings.gpu_probe.verified_ok,
                                settings.gpu_probe.mode,
                            ))
                        } else {
                            None
                        }
                    };
                    if let Some((ok, mode)) = cached {
                        eprintln!(
                            "gpu probe: cached verdict for whisper {version}: gpu_ok={ok} mode={mode:?}"
                        );
                        // The probe body never runs on a cache hit, so the in-memory
                        // compute path has to be restored here. Without this the child
                        // would spawn without the fp32 workaround and silently fall back
                        // to the fp16 kernels that failed the probe in the first place.
                        whisper::seed_gpu_mode_from_cache(mode);
                        *probe_state.gpu_verified.lock() = Some(ok);
                        return;
                    }
                    let ok = whisper::run_gpu_probe();
                    {
                        let mut settings = probe_state.settings.lock();
                          settings.gpu_probe = crate::settings::GpuProbeVerdict {
                              verified_ok: ok,
                              whisper_version: version.clone(),
                              probe_rev: whisper::GPU_PROBE_REV,
                              mode: whisper::probed_gpu_mode(),
                          };
                        if let Err(e) = settings.save() {
                            eprintln!("gpu probe: failed to persist verdict ({e:#})");
                        }
                    }
*probe_state.gpu_verified.lock() = Some(ok);
                  })
                  .expect("failed to spawn gpu probe thread");

              // Host speed calibration. Runs on the same background thread so the
              // extra transcription never delays the window. A stored measurement
              // for this whisper version is reused, so this costs one run per
              // machine rather than per launch.
              let calibrate_state = Arc::clone(&state_for_setup);
              std::thread::Builder::new()
                  .name("host-calibration".into())
                  .spawn(move || {
                      let version = whisper::whisper_cli_version();
                      let cached = {
                          let settings = calibrate_state.settings.lock();
                          settings
                              .host_calibration
                              .is_usable(&version, whisper::CALIBRATION_REV)
                      };
                      if cached {
                          let settings = calibrate_state.settings.lock();
                          let stored = settings.host_calibration.cost_rate;
                          whisper::record_host_cost_rate(stored);
                          eprintln!(
                              "calibration: cached measurement for whisper {version}: \
                             {stored:.4} s/audio-s/unit"
                          );
                          return;
                      }
                      let Some(measurement) = whisper::calibrate_host() else {
                          return;
                      };
                      let mut settings = calibrate_state.settings.lock();
                      settings.host_calibration = measurement;
                      if let Err(e) = settings.save() {
                          eprintln!("calibration: failed to persist measurement ({e:#})");
                      }
                  })
                  .expect("failed to spawn host calibration thread");
              Ok(())
          })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
