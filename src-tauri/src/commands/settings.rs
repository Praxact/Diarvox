use crate::hotkey::{parse_combo, set_combo, set_mode, HotkeyMode};
use crate::settings::{DictationSettings, OverlayPosition};
use crate::startup;
use crate::{refresh_tray_tooltip, AppState};
use std::sync::Arc;
use tauri::{AppHandle, State};
/// Returns the current persisted settings (frontend Settings window).
#[tauri::command]
pub(crate) fn get_settings(state: State<'_, Arc<AppState>>) -> DictationSettings {
    state.settings.lock().clone()
}

/// Persists settings and applies the live-changable parts (hotkey, startup).
#[tauri::command]
pub(crate) fn save_settings(
    app: AppHandle,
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

    refresh_tray_tooltip(&app);

    Ok(settings)
}

#[tauri::command]
pub(crate) fn save_overlay_position(
    state: State<'_, Arc<AppState>>,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let mut settings = state.settings.lock();
    settings.overlay_position = Some(OverlayPosition { x, y });
    settings.save().map_err(|e| e.to_string())
}
