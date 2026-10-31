//! Global hotkey subsystem — spec §3.1 / §7 (configurable combo).
//!
//! A `WH_KEYBOARD_LL` low-level hook installed on a dedicated Win32
//! message-loop thread. The hook callback is deliberately fast and
//! non-blocking: it only flips `AtomicBool`s and pushes events to a channel.
//! The combo is configurable at runtime via `set_combo` (settings rebind).

use anyhow::{Context, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL,
};

// WM_* message ids (windows-rs exports KEYDOWN/SYSKEYDOWN; key-up inferred by absence)
const WM_KEYDOWN: u32 = 0x0100;
const WM_SYSKEYDOWN: u32 = 0x0104;

// Common virtual key codes for the optional non-modifier key.
const VK_SPACE: u16 = 0x20;
const VK_ENTER: u16 = 0x0D;
const VK_TAB: u16 = 0x09;
const VK_ESCAPE: u16 = 0x1B;
const VK_BACK: u16 = 0x08;

/// A press-and-hold combo, e.g. Ctrl+Win or Ctrl+Alt+Space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Optional non-modifier key (virtual key code). None = modifiers only.
    pub key: Option<u16>,
}

impl Default for HotkeyCombo {
    fn default() -> Self {
        // Changed from Ctrl+Win (which opens Start menu and swallows the Win key-up)
        // to Ctrl+Alt — reliable low-level hook without OS interception.
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            key: None,
        }
    }
}

/// Press behavior: hold-to-record vs press-to-toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HotkeyMode {
    /// Hold the combo to record, release to stop (default).
    #[default]
    Hold,
    /// Press once to start, press again to stop.
    Toggle,
}

impl HotkeyMode {
    /// Parses the persisted setting; unknown values fall back to Hold.
    pub fn parse(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "toggle" => HotkeyMode::Toggle,
            _ => HotkeyMode::Hold,
        }
    }
}

/// Parses a display string like "Ctrl+Win", "Ctrl+Alt+Space", "Alt+Shift+E".
pub fn parse_combo(s: &str) -> Result<HotkeyCombo> {
    // Start blank (NOT Default): every flag must come from the string, so any
    // user combo — "Win", "Shift+X", "Ctrl+Win" — parses exactly as written
    // instead of silently inheriting Ctrl+Alt.
    let mut combo = HotkeyCombo {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        key: None,
    };
    let mut key: Option<u16> = None;
    for token in s.split('+') {
        let t = token.trim();
        match t.to_lowercase().as_str() {
            "ctrl" | "control" => combo.ctrl = true,
            "alt" => combo.alt = true,
            "shift" => combo.shift = true,
            "win" | "meta" | "super" | "windows" => combo.win = true,
            "space" => key = Some(VK_SPACE),
            "enter" | "return" => key = Some(VK_ENTER),
            "tab" => key = Some(VK_TAB),
            "esc" | "escape" => key = Some(VK_ESCAPE),
            "backspace" | "back" => key = Some(VK_BACK),
            "f1" | "f2" | "f3" | "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f10" | "f11"
            | "f12" => {
                let n: u16 = t[1..].parse().context("invalid F-key")?;
                key = Some(0x6F + n); // VK_F1 = 0x70
            }
            "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                let n: u16 = t.parse().context("invalid number")?;
                key = Some(0x30 + n);
            }
            single if single.len() == 1 => {
                let c = single.chars().next().unwrap().to_ascii_uppercase();
                if c.is_ascii_alphabetic() {
                    key = Some(c as u16); // VK_A..VK_Z = 0x41..0x5A
                } else {
                    anyhow::bail!("unsupported key in combo: {t}");
                }
            }
            other => anyhow::bail!("unsupported key in combo: {other}"),
        }
    }
    if !combo.ctrl && !combo.alt && !combo.shift && !combo.win {
        anyhow::bail!("combo must include at least one modifier (Ctrl/Alt/Shift/Win)");
    }
    combo.key = key;
    Ok(combo)
}

/// Events emitted by the hook to the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// Combo fully pressed and we weren't already recording.
    Start,
    /// Any combo key released while recording.
    Stop,
}

/// Shared state read by the hook callback. Only cheap atomic ops / a short
/// mutex to push to the channel — never inference.
struct HookShared {
    combo: RwLock<HotkeyCombo>,
    mode: RwLock<HotkeyMode>,
    ctrl_pressed: AtomicBool,
    alt_pressed: AtomicBool,
    shift_pressed: AtomicBool,
    win_pressed: AtomicBool,
    key_pressed: AtomicBool,
    recording: AtomicBool,
    /// Toggle mode only: a release has been observed since Start, so the next
    /// full press means Stop (key auto-repeat while held never sets this).
    released_since_start: AtomicBool,
    tx: Mutex<Option<Sender<HotkeyEvent>>>,
}

/// Global accessible from the Win32 callback (single-instance by design).
static HOOK_STATE: OnceLock<Arc<HookShared>> = OnceLock::new();

/// Applies `update` to the hook state when the hook is installed; no-op before.
fn update_hook_state(update: impl FnOnce(&HookShared)) {
    if let Some(state) = HOOK_STATE.get() {
        update(state);
    }
}

/// Updates the active combo at runtime (settings "press your new combo").
pub fn set_combo(combo: HotkeyCombo) {
    update_hook_state(|state| *state.combo.write().unwrap() = combo);
}

/// Updates the press behavior at runtime (hotkey mode toggle).
pub fn set_mode(mode: HotkeyMode) {
    update_hook_state(|state| *state.mode.write().unwrap() = mode);
}

/// The low-level keyboard hook. Must return fast; delegate everything heavy.
unsafe extern "system" fn low_level_keyboard_proc(
    ncode: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state = match HOOK_STATE.get() {
        Some(s) => s,
        None => return LRESULT(0),
    };

    if ncode >= 0 {
        let kb = *(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode as u16;
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;

        // Track only keys we care about — but also use GetAsyncKeyState as fallback
        // for the Win key which is swallowed by the Start menu.
        if vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 || vk == VK_CONTROL.0 {
            state.ctrl_pressed.store(is_down, Ordering::Relaxed);
        }
        if vk == VK_LMENU.0 || vk == VK_RMENU.0 || vk == VK_MENU.0 {
            state.alt_pressed.store(is_down, Ordering::Relaxed);
        }
        if vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0 || vk == VK_SHIFT.0 {
            state.shift_pressed.store(is_down, Ordering::Relaxed);
        }
        if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
            state.win_pressed.store(is_down, Ordering::Relaxed);
        }
        if let Some(combo_key) = state.combo.read().unwrap().key {
            if vk == combo_key {
                state.key_pressed.store(is_down, Ordering::Relaxed);
            }
        }

        // For modifiers, also check the real async state — Win key up is often
        // swallowed when the Start menu opens, so the hook's tracked flag stays stuck.
        let combo = state.combo.read().unwrap().clone();
        let toggle = matches!(*state.mode.read().unwrap(), HotkeyMode::Toggle);
        let ctrl_down = state.ctrl_pressed.load(Ordering::Relaxed)
            || (combo.ctrl && is_async_down(VK_CONTROL.0));
        let alt_down =
            state.alt_pressed.load(Ordering::Relaxed) || (combo.alt && is_async_down(VK_MENU.0));
        let shift_down = state.shift_pressed.load(Ordering::Relaxed)
            || (combo.shift && is_async_down(VK_SHIFT.0));
        let win_down = state.win_pressed.load(Ordering::Relaxed)
            || (combo.win && (is_async_down(VK_LWIN.0) || is_async_down(VK_RWIN.0)));
        let key_down = combo.key.is_none()
            || state.key_pressed.load(Ordering::Relaxed)
            || combo.key.map(is_async_down).unwrap_or(false);

        let all_down = (!combo.ctrl || ctrl_down)
            && (!combo.alt || alt_down)
            && (!combo.shift || shift_down)
            && (!combo.win || win_down)
            && key_down;
        let recording = state.recording.load(Ordering::Relaxed);

        if all_down && !recording {
            state.recording.store(true, Ordering::Relaxed);
            state.released_since_start.store(false, Ordering::Relaxed);
            if let Some(tx) = state.tx.lock().unwrap().as_ref() {
                let _ = tx.send(HotkeyEvent::Start);
            }
        } else if recording && !all_down {
            if toggle {
                // Toggle mode: the release after Start only arms the second press.
                state.released_since_start.store(true, Ordering::Relaxed);
            } else {
                state.recording.store(false, Ordering::Relaxed);
                if let Some(tx) = state.tx.lock().unwrap().as_ref() {
                    let _ = tx.send(HotkeyEvent::Stop);
                }
            }
        } else if toggle
            && recording
            && all_down
            && state.released_since_start.load(Ordering::Relaxed)
        {
            // Toggle mode: second full press stops. Auto-repeat while held can't
            // stop — the arm flag is still false until a release is observed.
            state.recording.store(false, Ordering::Relaxed);
            if let Some(tx) = state.tx.lock().unwrap().as_ref() {
                let _ = tx.send(HotkeyEvent::Stop);
            }
        }
    }

    // Always chain to the next hook so other apps still receive keys.
    CallNextHookEx(None, ncode, wparam, lparam)
}

#[inline]
fn is_async_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// Installs the global hotkey hook on a dedicated thread with its own Win32
/// message loop (`GetMessage`/`DispatchMessage` — tauri won't pump these).
pub fn start_hotkey(
    tx: Sender<HotkeyEvent>,
    combo: HotkeyCombo,
    mode: HotkeyMode,
) -> Result<thread::JoinHandle<()>> {
    let state = Arc::new(HookShared {
        combo: RwLock::new(combo),
        mode: RwLock::new(mode),
        ctrl_pressed: AtomicBool::new(false),
        alt_pressed: AtomicBool::new(false),
        shift_pressed: AtomicBool::new(false),
        win_pressed: AtomicBool::new(false),
        key_pressed: AtomicBool::new(false),
        recording: AtomicBool::new(false),
        released_since_start: AtomicBool::new(false),
        tx: Mutex::new(Some(tx)),
    });
    let _ = HOOK_STATE.set(Arc::clone(&state));

    let handle = thread::Builder::new()
        .name("hotkey-hook".to_string())
        .spawn(move || {
            unsafe {
                let hook = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(low_level_keyboard_proc),
                    HINSTANCE::default(),
                    0, // global hook
                )
                .expect("failed to install WH_KEYBOARD_LL hook");

                // Pump messages forever — required for the hook to fire.
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                UnhookWindowsHookEx(hook).ok();
            }
        })
        .context("failed to spawn hotkey hook thread")?;

    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hotkey_mode_should_default_to_hold() {
        assert_eq!(HotkeyMode::parse("toggle"), HotkeyMode::Toggle);
        assert_eq!(HotkeyMode::parse("hold"), HotkeyMode::Hold);
        assert_eq!(HotkeyMode::parse("nonsense"), HotkeyMode::Hold);
    }
}
