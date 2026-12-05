//! Global hotkey subsystem — spec §3.1 / §7 (configurable combo).
//!
//! Combo parsing and event types are platform-neutral. The actual listener is
//! a Windows low-level keyboard hook today; the Linux evdev helper lands in
//! Phase 2 behind the same interface.

use anyhow::{Context, Result};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

#[cfg(not(windows))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use linux as imp;
#[cfg(windows)]
use windows as imp;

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
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => combo.ctrl = true,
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

/// Why the platform listener could not observe the global hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))] // Constructed only by the Linux helper.
pub enum HotkeyError {
    /// The process cannot open Linux evdev devices.
    PermissionDenied,
    /// The listener binary is missing or unusable.
    ListenerUnavailable,
    /// The listener process exited unexpectedly.
    ListenerCrashed,
}

impl HotkeyError {
    /// Short user-facing explanation shown in the tray and settings error area.
    pub fn message(self) -> &'static str {
        match self {
            HotkeyError::PermissionDenied => {
                "Hotkey needs input-device access. Add your user to the input group and log back in."
            }
            HotkeyError::ListenerUnavailable => {
                "Hotkey listener is unavailable. Reinstall Diarvox or run the Linux build script."
            }
            HotkeyError::ListenerCrashed => {
                "Hotkey listener stopped unexpectedly. Restart Diarvox to try again."
            }
        }
    }
}

/// Events emitted by the hook to the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))] // Windows hook never reports listener errors.
pub enum HotkeyEvent {
    /// Combo fully pressed and we weren't already recording.
    Start,
    /// Any combo key released while recording.
    Stop,
    /// The platform listener cannot currently observe the combo.
    Error(HotkeyError),
}

/// Updates the active combo at runtime (settings "press your new combo").
pub fn set_combo(combo: HotkeyCombo) {
    imp::set_combo(combo);
}

/// Updates the press behavior at runtime (hotkey mode toggle).
pub fn set_mode(mode: HotkeyMode) {
    imp::set_mode(mode);
}

/// Installs the global hotkey listener on a dedicated thread.
pub fn start_hotkey(
    tx: Sender<HotkeyEvent>,
    combo: HotkeyCombo,
    mode: HotkeyMode,
) -> Result<JoinHandle<()>> {
    imp::start_hotkey(tx, combo, mode)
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

    #[test]
    fn parse_combo_should_accept_command_or_control_and_super_aliases() {
        let combo = parse_combo("CommandOrControl+Alt+Space").unwrap();
        assert!(combo.ctrl && combo.alt && !combo.shift && !combo.win);
        assert_eq!(combo.key, Some(0x20));

        let combo = parse_combo("Super+E").unwrap();
        assert!(combo.win);
        assert_eq!(combo.key, Some(0x45));
    }

    #[test]
    fn hotkey_error_messages_should_be_actionable() {
        assert!(HotkeyError::PermissionDenied
            .message()
            .contains("input group"));
        assert!(HotkeyError::ListenerUnavailable
            .message()
            .contains("build script"));
        assert!(HotkeyError::ListenerCrashed
            .message()
            .contains("Restart Diarvox"));
    }
}
