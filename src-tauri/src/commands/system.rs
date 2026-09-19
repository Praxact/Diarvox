use cpal::traits::{DeviceTrait, HostTrait};
use tauri::AppHandle;
/// Lists cpal input devices (for the Settings mic dropdown).
#[tauri::command]
pub(crate) fn get_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|d| d.name().ok())
        .collect::<Vec<String>>()
}

/// Copies text to the OS clipboard (history Copy button — no focus games,
/// unlike pasting, so it always lands exactly where Ctrl+V goes next).
#[tauri::command]
pub(crate) fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_text(text))
        .map_err(|e| e.to_string())
}

/// Quits the daemon from the Settings window.
#[tauri::command]
pub(crate) fn quit_app(app: AppHandle) {
    app.exit(0);
}
