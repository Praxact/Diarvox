//! Hotkey parsing and the pure pressed-key state machine.
//!
//! This module deliberately has no dependency on evdev, so the protocol and
//! state transitions can be unit-tested on any platform.

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

pub const KEY_LEFTCTRL: u16 = 29;
pub const KEY_RIGHTCTRL: u16 = 97;
pub const KEY_LEFTALT: u16 = 56;
pub const KEY_RIGHTALT: u16 = 100;
pub const KEY_LEFTSHIFT: u16 = 42;
pub const KEY_RIGHTSHIFT: u16 = 54;
pub const KEY_LEFTMETA: u16 = 125;
pub const KEY_RIGHTMETA: u16 = 126;

/// A supported non-modifier key. Discriminants are Linux input event codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Key {
    A = 30,
    B = 48,
    C = 46,
    D = 32,
    E = 18,
    F = 33,
    G = 34,
    H = 35,
    I = 23,
    J = 36,
    K = 37,
    L = 38,
    M = 50,
    N = 49,
    O = 24,
    P = 25,
    Q = 16,
    R = 19,
    S = 31,
    T = 20,
    U = 22,
    V = 47,
    W = 17,
    X = 45,
    Y = 21,
    Z = 44,
    Digit0 = 11,
    Digit1 = 2,
    Digit2 = 3,
    Digit3 = 4,
    Digit4 = 5,
    Digit5 = 6,
    Digit6 = 7,
    Digit7 = 8,
    Digit8 = 9,
    Digit9 = 10,
    Space = 57,
    Enter = 28,
    Tab = 15,
    Escape = 1,
    Backspace = 14,
    F1 = 59,
    F2 = 60,
    F3 = 61,
    F4 = 62,
    F5 = 63,
    F6 = 64,
    F7 = 65,
    F8 = 66,
    F9 = 67,
    F10 = 68,
    F11 = 87,
    F12 = 88,
}

impl Key {
    pub fn code(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: Option<Key>,
}

impl Combo {
    /// Parses the names emitted by `src-tauri/src/hotkey/linux.rs`.
    pub fn parse(input: &str) -> Result<Self, ComboError> {
        if input.trim().is_empty() {
            return Err(ComboError::Empty);
        }

        let mut combo = Self::default();
        for part in input.split('+') {
            let token = part.trim();
            if token.is_empty() {
                return Err(ComboError::EmptyPart);
            }

            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => combo.ctrl = true,
                "alt" | "option" => combo.alt = true,
                "shift" => combo.shift = true,
                "super" | "meta" | "win" | "command" | "cmd" => combo.win = true,
                _ => {
                    let Some(key) = parse_key(token) else {
                        return Err(ComboError::Unknown(token.to_string()));
                    };
                    combo.key = Some(key);
                }
            }
        }

        if combo.key.is_none() && !combo.has_modifier() {
            return Err(ComboError::Empty);
        }
        Ok(combo)
    }

    pub fn has_modifier(self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }

    pub fn is_satisfied(self, pressed: &PressedKeys) -> bool {
        let ctrl = pressed.contains(KEY_LEFTCTRL) || pressed.contains(KEY_RIGHTCTRL);
        let alt = pressed.contains(KEY_LEFTALT) || pressed.contains(KEY_RIGHTALT);
        let shift = pressed.contains(KEY_LEFTSHIFT) || pressed.contains(KEY_RIGHTSHIFT);
        let win = pressed.contains(KEY_LEFTMETA) || pressed.contains(KEY_RIGHTMETA);

        (!self.ctrl || ctrl)
            && (!self.alt || alt)
            && (!self.shift || shift)
            && (!self.win || win)
            && self.key.is_none_or(|key| pressed.contains(key.code()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComboError {
    Empty,
    EmptyPart,
    Unknown(String),
}

impl fmt::Display for ComboError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "hotkey combo is empty"),
            Self::EmptyPart => write!(f, "hotkey combo contains an empty part"),
            Self::Unknown(token) => write!(f, "unrecognized key or modifier '{token}'"),
        }
    }
}

impl Error for ComboError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    KeyDown,
    KeyUp,
}

impl Transition {
    // Only the Linux event loop uses this; the parser tests compile on Windows.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn line(self) -> &'static str {
        match self {
            Self::KeyDown => "KEY_DOWN",
            Self::KeyUp => "KEY_UP",
        }
    }
}

#[derive(Debug, Default)]
pub struct PressedKeys {
    keys: HashSet<u16>,
}

impl PressedKeys {
    pub fn insert(&mut self, code: u16) {
        self.keys.insert(code);
    }

    pub fn remove(&mut self, code: u16) {
        self.keys.remove(&code);
    }

    pub fn contains(&self, code: u16) -> bool {
        self.keys.contains(&code)
    }

    pub fn clear(&mut self) {
        self.keys.clear();
    }
}

#[derive(Debug)]
pub struct StateMachine {
    combo: Combo,
    pressed: PressedKeys,
    active: bool,
}

impl StateMachine {
    pub fn new(combo: Combo) -> Self {
        Self {
            combo,
            pressed: PressedKeys::default(),
            active: false,
        }
    }

    /// Applies one evdev key value. Repeat events (`2`) are ignored so key
    /// repeat cannot emit duplicate transitions.
    pub fn handle(&mut self, code: u16, value: i32) -> Option<Transition> {
        if value == 2 {
            return None;
        }

        let pressed = value == 1;
        if pressed {
            self.pressed.insert(code);
        } else {
            self.pressed.remove(code);
        }

        let satisfied = self.combo.is_satisfied(&self.pressed);
        if self.combo.key.is_none() {
            self.handle_modifier_only(code, pressed, satisfied)
        } else {
            self.handle_key_combo(code, pressed, satisfied)
        }
    }

    /// Clears all held keys and releases an active combo. Called when a device
    /// disappears or its evdev state is reset.
    pub fn reset(&mut self) -> Option<Transition> {
        self.pressed.clear();
        if self.active {
            self.active = false;
            Some(Transition::KeyUp)
        } else {
            None
        }
    }

    fn handle_modifier_only(
        &mut self,
        code: u16,
        pressed: bool,
        satisfied: bool,
    ) -> Option<Transition> {
        if pressed && is_modifier_code(code) && satisfied && !self.active {
            self.active = true;
            Some(Transition::KeyDown)
        } else if !pressed && self.active && !satisfied {
            self.active = false;
            Some(Transition::KeyUp)
        } else {
            None
        }
    }

    fn handle_key_combo(
        &mut self,
        code: u16,
        pressed: bool,
        satisfied: bool,
    ) -> Option<Transition> {
        let target = self.combo.key.map(Key::code);
        if pressed && target == Some(code) && satisfied && !self.active {
            self.active = true;
            Some(Transition::KeyDown)
        } else if !pressed && self.active && (target == Some(code) || !satisfied) {
            self.active = false;
            Some(Transition::KeyUp)
        } else {
            None
        }
    }
}

pub fn is_modifier_code(code: u16) -> bool {
    matches!(
        code,
        KEY_LEFTCTRL
            | KEY_RIGHTCTRL
            | KEY_LEFTALT
            | KEY_RIGHTALT
            | KEY_LEFTSHIFT
            | KEY_RIGHTSHIFT
            | KEY_LEFTMETA
            | KEY_RIGHTMETA
    )
}

fn parse_key(token: &str) -> Option<Key> {
    match token.to_ascii_lowercase().as_str() {
        "a" => Some(Key::A),
        "b" => Some(Key::B),
        "c" => Some(Key::C),
        "d" => Some(Key::D),
        "e" => Some(Key::E),
        "f" => Some(Key::F),
        "g" => Some(Key::G),
        "h" => Some(Key::H),
        "i" => Some(Key::I),
        "j" => Some(Key::J),
        "k" => Some(Key::K),
        "l" => Some(Key::L),
        "m" => Some(Key::M),
        "n" => Some(Key::N),
        "o" => Some(Key::O),
        "p" => Some(Key::P),
        "q" => Some(Key::Q),
        "r" => Some(Key::R),
        "s" => Some(Key::S),
        "t" => Some(Key::T),
        "u" => Some(Key::U),
        "v" => Some(Key::V),
        "w" => Some(Key::W),
        "x" => Some(Key::X),
        "y" => Some(Key::Y),
        "z" => Some(Key::Z),
        "0" => Some(Key::Digit0),
        "1" => Some(Key::Digit1),
        "2" => Some(Key::Digit2),
        "3" => Some(Key::Digit3),
        "4" => Some(Key::Digit4),
        "5" => Some(Key::Digit5),
        "6" => Some(Key::Digit6),
        "7" => Some(Key::Digit7),
        "8" => Some(Key::Digit8),
        "9" => Some(Key::Digit9),
        "space" => Some(Key::Space),
        "enter" | "return" => Some(Key::Enter),
        "tab" => Some(Key::Tab),
        "escape" | "esc" => Some(Key::Escape),
        "backspace" | "back" => Some(Key::Backspace),
        "f1" => Some(Key::F1),
        "f2" => Some(Key::F2),
        "f3" => Some(Key::F3),
        "f4" => Some(Key::F4),
        "f5" => Some(Key::F5),
        "f6" => Some(Key::F6),
        "f7" => Some(Key::F7),
        "f8" => Some(Key::F8),
        "f9" => Some(Key::F9),
        "f10" => Some(Key::F10),
        "f11" => Some(Key::F11),
        "f12" => Some(Key::F12),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_should_accept_modifier_aliases() {
        assert_eq!(
            Combo::parse("Control+Option+Shift+Meta").unwrap(),
            Combo {
                ctrl: true,
                alt: true,
                shift: true,
                win: true,
                key: None,
            }
        );
    }

    #[test]
    fn parse_should_accept_every_hotkey_name_emitted_by_the_app() {
        let names = [
            "Ctrl",
            "Alt",
            "Shift",
            "Super",
            "Space",
            "Enter",
            "Tab",
            "Escape",
            "Backspace",
            "F1",
            "F2",
            "F3",
            "F4",
            "F5",
            "F6",
            "F7",
            "F8",
            "F9",
            "F10",
            "F11",
            "F12",
            "A",
            "B",
            "C",
            "D",
            "E",
            "F",
            "G",
            "H",
            "I",
            "J",
            "K",
            "L",
            "M",
            "N",
            "O",
            "P",
            "Q",
            "R",
            "S",
            "T",
            "U",
            "V",
            "W",
            "X",
            "Y",
            "Z",
            "0",
            "1",
            "2",
            "3",
            "4",
            "5",
            "6",
            "7",
            "8",
            "9",
        ];

        for name in names {
            assert!(
                Combo::parse(&format!("Ctrl+{name}")).is_ok(),
                "failed to parse {name}"
            );
        }
    }

    #[test]
    fn parse_should_reject_an_unknown_key() {
        assert_eq!(
            Combo::parse("Ctrl+Unknown"),
            Err(ComboError::Unknown("Unknown".to_string()))
        );
    }

    #[test]
    fn parse_should_reject_an_empty_combo() {
        assert_eq!(Combo::parse("  "), Err(ComboError::Empty));
    }

    #[test]
    fn parse_should_reject_an_empty_part() {
        assert_eq!(Combo::parse("Ctrl++A"), Err(ComboError::EmptyPart));
    }

    #[test]
    fn modifier_only_combo_should_emit_one_down_and_one_up() {
        let mut state = StateMachine::new(Combo::parse("Ctrl+Alt").unwrap());

        assert_eq!(state.handle(KEY_LEFTCTRL, 1), None);
        assert_eq!(state.handle(KEY_LEFTALT, 1), Some(Transition::KeyDown));
        assert_eq!(state.handle(KEY_LEFTCTRL, 0), Some(Transition::KeyUp));
        assert_eq!(state.handle(KEY_LEFTALT, 0), None);
    }

    #[test]
    fn key_combo_should_emit_down_and_up_for_the_target_key() {
        let mut state = StateMachine::new(Combo::parse("Ctrl+Alt+A").unwrap());

        assert_eq!(state.handle(KEY_LEFTCTRL, 1), None);
        assert_eq!(state.handle(KEY_LEFTALT, 1), None);
        assert_eq!(state.handle(Key::A.code(), 1), Some(Transition::KeyDown));
        assert_eq!(state.handle(Key::A.code(), 0), Some(Transition::KeyUp));
    }

    #[test]
    fn repeated_key_events_should_not_duplicate_transitions() {
        let mut state = StateMachine::new(Combo::parse("Ctrl+A").unwrap());

        assert_eq!(state.handle(KEY_LEFTCTRL, 1), None);
        assert_eq!(state.handle(Key::A.code(), 1), Some(Transition::KeyDown));
        assert_eq!(state.handle(Key::A.code(), 2), None);
        assert_eq!(state.handle(Key::A.code(), 2), None);
        assert_eq!(state.handle(Key::A.code(), 0), Some(Transition::KeyUp));
    }

    #[test]
    fn releasing_a_required_modifier_first_should_release_the_combo() {
        let mut state = StateMachine::new(Combo::parse("Ctrl+Alt+A").unwrap());

        assert_eq!(state.handle(KEY_LEFTCTRL, 1), None);
        assert_eq!(state.handle(KEY_LEFTALT, 1), None);
        assert_eq!(state.handle(Key::A.code(), 1), Some(Transition::KeyDown));
        assert_eq!(state.handle(KEY_LEFTALT, 0), Some(Transition::KeyUp));
        assert_eq!(state.handle(KEY_LEFTCTRL, 0), None);
        assert_eq!(state.handle(Key::A.code(), 0), None);
    }

    #[test]
    fn releasing_an_extra_modifier_should_keep_the_combo_active() {
        let mut state = StateMachine::new(Combo::parse("Ctrl+A").unwrap());

        assert_eq!(state.handle(KEY_LEFTCTRL, 1), None);
        assert_eq!(state.handle(Key::A.code(), 1), Some(Transition::KeyDown));
        assert_eq!(state.handle(KEY_LEFTSHIFT, 1), None);
        assert_eq!(state.handle(KEY_LEFTSHIFT, 0), None);
        assert_eq!(state.handle(Key::A.code(), 0), Some(Transition::KeyUp));
    }

    #[test]
    fn target_pressed_before_modifiers_should_not_activate() {
        let mut state = StateMachine::new(Combo::parse("Ctrl+Alt+A").unwrap());

        assert_eq!(state.handle(Key::A.code(), 1), None);
        assert_eq!(state.handle(KEY_LEFTCTRL, 1), None);
        assert_eq!(state.handle(KEY_LEFTALT, 1), None);
        assert_eq!(state.handle(Key::A.code(), 0), None);
    }

    #[test]
    fn reset_should_release_an_active_combo_once() {
        let mut state = StateMachine::new(Combo::parse("Super").unwrap());

        assert_eq!(state.handle(KEY_LEFTMETA, 1), Some(Transition::KeyDown));
        assert_eq!(state.reset(), Some(Transition::KeyUp));
        assert_eq!(state.reset(), None);
    }
}
