//! Windows low-level keyboard hook.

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

use super::{HotkeyCombo, HotkeyEvent, HotkeyMode};

// WM_* message ids (windows-rs exports KEYDOWN/SYSKEYDOWN; key-up inferred by absence)
const WM_KEYDOWN: u32 = 0x0100;
const WM_SYSKEYDOWN: u32 = 0x0104;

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
    press: Mutex<PressState>,
    tx: Mutex<Option<Sender<HotkeyEvent>>>,
}

#[derive(Debug, Default)]
struct PressState {
    recording: bool,
    /// Toggle mode only: a release has been observed since Start, so the next
    /// full press means Stop (key auto-repeat while held never sets this).
    released_since_start: bool,
    /// Toggle mode only: Stop was sent while the combo was still down; ignore
    /// it until the keys are released so the same press cannot re-trigger Start.
    awaiting_release: bool,
}

impl PressState {
    fn update(
        &mut self,
        all_down: bool,
        combo_released: bool,
        toggle: bool,
    ) -> Option<HotkeyEvent> {
        if self.awaiting_release {
            if combo_released {
                self.awaiting_release = false;
            }
            return None;
        }
        if all_down && !self.recording {
            self.recording = true;
            self.released_since_start = false;
            Some(HotkeyEvent::Start)
        } else if self.recording && !all_down {
            if toggle {
                // Toggle mode: the release after Start only arms the second press.
                self.released_since_start = true;
            } else {
                self.recording = false;
                return Some(HotkeyEvent::Stop);
            }
            None
        } else if toggle && self.recording && all_down && self.released_since_start {
            // Toggle mode: second full press stops. Auto-repeat while held can't
            // stop — the arm flag is still false until a release is observed.
            self.recording = false;
            self.released_since_start = false;
            self.awaiting_release = true;
            Some(HotkeyEvent::Stop)
        } else {
            None
        }
    }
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
pub(super) fn set_combo(combo: HotkeyCombo) {
    update_hook_state(|state| *state.combo.write().unwrap() = combo);
}

/// Updates the press behavior at runtime (hotkey mode toggle).
pub(super) fn set_mode(mode: HotkeyMode) {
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
        // Tracked key events, not GetAsyncKeyState: the async state can still
        // report a just-released key as down inside this hook callback.
        let physical_all_down = (!combo.ctrl || state.ctrl_pressed.load(Ordering::Relaxed))
            && (!combo.alt || state.alt_pressed.load(Ordering::Relaxed))
            && (!combo.shift || state.shift_pressed.load(Ordering::Relaxed))
            && (!combo.win || state.win_pressed.load(Ordering::Relaxed))
            && (combo.key.is_none() || state.key_pressed.load(Ordering::Relaxed));
        let combo_released = !physical_all_down || !all_down;
        let event = state
            .press
            .lock()
            .unwrap()
            .update(all_down, combo_released, toggle);
        if let Some(event) = event {
            if let Some(tx) = state.tx.lock().unwrap().as_ref() {
                let _ = tx.send(event);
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
pub(super) fn start_hotkey(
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
        press: Mutex::new(PressState::default()),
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
    fn toggle_stop_should_not_restart_while_combo_stays_down() {
        let mut press = PressState::default();
        assert_eq!(press.update(true, false, true), Some(HotkeyEvent::Start));
        assert_eq!(press.update(false, true, true), None);
        assert_eq!(press.update(true, false, true), Some(HotkeyEvent::Stop));

        // Still-held modifiers after Stop must not re-trigger Start.
        assert_eq!(press.update(true, false, true), None);
        assert_eq!(press.update(true, false, true), None);

        // Release can still look down via async state; it must clear the guard
        // without re-triggering Start.
        assert_eq!(press.update(true, true, true), None);

        // A fresh press after release starts normally.
        assert_eq!(press.update(true, false, true), Some(HotkeyEvent::Start));
    }

    #[test]
    fn toggle_should_wait_for_release_before_stopping() {
        let mut press = PressState::default();
        assert_eq!(press.update(true, false, true), Some(HotkeyEvent::Start));

        // Auto-repeat while the first press is still held must not stop.
        assert_eq!(press.update(true, false, true), None);
        assert_eq!(press.update(false, true, true), None);
        assert_eq!(press.update(true, false, true), Some(HotkeyEvent::Stop));
    }

    #[test]
    fn hold_mode_should_start_on_press_and_stop_on_release() {
        let mut press = PressState::default();
        assert_eq!(press.update(true, false, false), Some(HotkeyEvent::Start));
        assert_eq!(press.update(false, true, false), Some(HotkeyEvent::Stop));
    }
}
