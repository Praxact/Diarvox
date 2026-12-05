//! Linux global hotkey listener backed by the bundled evdev helper.
//!
//! The helper opens `/dev/input/event*` directly and reports only combo
//! transitions. Diarvox owns the hold/toggle state machine here so changing the
//! mode does not require restarting the helper.

use super::{HotkeyCombo, HotkeyError, HotkeyEvent, HotkeyMode};
use anyhow::{anyhow, bail, Context, Result};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const HELPER_NAME: &str = "linux-key-listener";
const START_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(16);

static SHARED: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

struct Shared {
    combo: RwLock<HotkeyCombo>,
    mode: RwLock<HotkeyMode>,
    child: Mutex<Option<Child>>,
    running: AtomicBool,
    restart: AtomicBool,
}

impl Shared {
    fn new(combo: HotkeyCombo, mode: HotkeyMode) -> Self {
        Self {
            combo: RwLock::new(combo),
            mode: RwLock::new(mode),
            child: Mutex::new(None),
            running: AtomicBool::new(true),
            restart: AtomicBool::new(false),
        }
    }

    fn stop_child(&self) {
        let child = self.child.lock().ok().and_then(|mut guard| guard.take());
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub(crate) fn set_combo(combo: HotkeyCombo) {
    let Some(shared) = current_shared() else {
        return;
    };
    let changed = match shared.combo.write() {
        Ok(mut current) if *current != combo => {
            *current = combo;
            true
        }
        _ => false,
    };
    if changed {
        // Kill the helper so the worker's stdout read unblocks; the flag also
        // covers the spawn window before the child handle is stored.
        shared.restart.store(true, Ordering::SeqCst);
        shared.stop_child();
    }
}

pub(crate) fn set_mode(mode: HotkeyMode) {
    if let Some(shared) = current_shared() {
        if let Ok(mut current) = shared.mode.write() {
            *current = mode;
        }
    }
}

pub(crate) fn start_hotkey(
    tx: Sender<HotkeyEvent>,
    combo: HotkeyCombo,
    mode: HotkeyMode,
) -> Result<JoinHandle<()>> {
    let helper = find_helper().context(
        "Linux key listener not found. Run `npm run build:linux-key-listener` \
         or install the Diarvox Linux package.",
    )?;
    let initial_arg = combo_to_arg(&combo)?;
    let shared = Arc::new(Shared::new(combo, mode));

    replace_shared(shared.clone());

    thread::Builder::new()
        .name("linux-hotkey".into())
        .spawn(move || run(shared, tx, helper, initial_arg))
        .context("spawn linux hotkey thread")
}

fn current_shared() -> Option<Arc<Shared>> {
    SHARED.lock().ok().and_then(|guard| guard.clone())
}

fn replace_shared(shared: Arc<Shared>) {
    let previous = SHARED
        .lock()
        .ok()
        .and_then(|mut guard| guard.replace(shared));
    if let Some(previous) = previous {
        previous.running.store(false, Ordering::SeqCst);
        previous.stop_child();
    }
}

fn run(shared: Arc<Shared>, tx: Sender<HotkeyEvent>, helper: PathBuf, initial_arg: String) {
    let mut stdout: Option<BufReader<ChildStdout>> = None;
    let mut current_arg = initial_arg;
    let mut failures = 0u32;
    let mut active = false;

    while shared.running.load(Ordering::SeqCst) {
        if shared.restart.swap(false, Ordering::SeqCst) {
            stdout = None;
            shared.stop_child();
            if active {
                active = false;
                let _ = tx.send(HotkeyEvent::Stop);
            }
        }

        let desired = match shared.combo.read() {
            Ok(combo) => match combo_to_arg(&combo) {
                Ok(arg) => arg,
                Err(error) => {
                    eprintln!("linux hotkey combo: {error:#}");
                    let _ = tx.send(HotkeyEvent::Error(HotkeyError::ListenerUnavailable));
                    return;
                }
            },
            Err(_) => {
                let _ = tx.send(HotkeyEvent::Error(HotkeyError::ListenerUnavailable));
                return;
            }
        };

        if stdout.is_none() || desired != current_arg {
            if active {
                active = false;
                let _ = tx.send(HotkeyEvent::Stop);
            }
            current_arg = desired;
            shared.stop_child();
            match spawn_helper(&helper, &current_arg) {
                Ok((new_child, new_stdout)) => {
                    if let Ok(mut slot) = shared.child.lock() {
                        *slot = Some(new_child);
                    }
                    stdout = Some(new_stdout);
                    if shared.restart.swap(false, Ordering::SeqCst) {
                        shared.stop_child();
                        stdout = None;
                        continue;
                    }
                }
                Err(error) => {
                    eprintln!("linux hotkey helper failed to start: {error:#}");
                    let _ = tx.send(HotkeyEvent::Error(HotkeyError::ListenerUnavailable));
                    failures = failures.saturating_add(1);
                    interruptible_sleep(&shared, backoff(failures));
                    continue;
                }
            }
        }

        let Some(reader) = stdout.as_mut() else {
            continue;
        };
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => {
                stdout = None;
                shared.stop_child();
                let combo_changed = shared
                    .combo
                    .read()
                    .map(|combo| combo_to_arg(&combo).is_ok_and(|arg| arg != current_arg))
                    .unwrap_or(true);
                if combo_changed {
                    failures = 0;
                    continue;
                }
                if active {
                    active = false;
                    let _ = tx.send(HotkeyEvent::Stop);
                }
                failures = failures.saturating_add(1);
                let _ = tx.send(HotkeyEvent::Error(HotkeyError::ListenerCrashed));
                eprintln!("linux hotkey helper exited unexpectedly (attempt {failures})");
                interruptible_sleep(&shared, backoff(failures));
            }
            Ok(_) => match line.trim() {
                "READY" => {
                    failures = 0;
                }
                "NO_PERMISSION" => {
                    eprintln!("linux hotkey helper cannot open input devices");
                    let _ = tx.send(HotkeyEvent::Error(HotkeyError::PermissionDenied));
                }
                "KEY_DOWN" => {
                    let toggle = shared
                        .mode
                        .read()
                        .map(|mode| *mode == HotkeyMode::Toggle)
                        .unwrap_or(false);
                    if toggle {
                        if active {
                            active = false;
                            let _ = tx.send(HotkeyEvent::Stop);
                        } else {
                            active = true;
                            let _ = tx.send(HotkeyEvent::Start);
                        }
                    } else if !active {
                        active = true;
                        let _ = tx.send(HotkeyEvent::Start);
                    }
                }
                "KEY_UP" => {
                    let toggle = shared
                        .mode
                        .read()
                        .map(|mode| *mode == HotkeyMode::Toggle)
                        .unwrap_or(false);
                    if !toggle && active {
                        active = false;
                        let _ = tx.send(HotkeyEvent::Stop);
                    }
                }
                other if !other.is_empty() => {
                    eprintln!("linux hotkey helper: {other}");
                }
                _ => {}
            },
            Err(error) => {
                stdout = None;
                shared.stop_child();
                eprintln!("linux hotkey helper read failed: {error}");
                if active {
                    active = false;
                    let _ = tx.send(HotkeyEvent::Stop);
                }
                failures = failures.saturating_add(1);
                let _ = tx.send(HotkeyEvent::Error(HotkeyError::ListenerCrashed));
                interruptible_sleep(&shared, backoff(failures));
            }
        }
    }

    if active {
        let _ = tx.send(HotkeyEvent::Stop);
    }
    shared.stop_child();
}

fn spawn_helper(helper: &Path, combo: &str) -> Result<(Child, BufReader<ChildStdout>)> {
    let mut child = Command::new(helper)
        .arg(combo)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("start {}", helper.display()))?;
    let stdout = child
        .stdout
        .take()
        .context("linux key listener did not expose stdout")?;
    Ok((child, BufReader::new(stdout)))
}

fn backoff(failures: u32) -> Duration {
    let seconds = START_BACKOFF.as_secs().saturating_mul(1 << failures.min(4));
    Duration::from_secs(seconds.min(MAX_BACKOFF.as_secs()))
}

fn interruptible_sleep(shared: &Shared, duration: Duration) {
    let step = Duration::from_millis(50);
    let mut waited = Duration::ZERO;
    while waited < duration
        && shared.running.load(Ordering::SeqCst)
        && !shared.restart.load(Ordering::SeqCst)
    {
        thread::sleep(step.min(duration - waited));
        waited += step;
    }
}

fn find_helper() -> Option<PathBuf> {
    let mut candidates = Vec::new();

    if let Some(path) = crate::whisper::resource_candidate(HELPER_NAME) {
        candidates.push(path);
    }
    if let Some(path) = crate::whisper::resource_candidate("vendor/linux/linux-key-listener") {
        candidates.push(path);
    }
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors() {
            candidates.push(dir.join(HELPER_NAME));
            candidates.push(dir.join("vendor/linux/linux-key-listener"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for dir in cwd.ancestors().take(4) {
            candidates.push(dir.join("vendor/linux/linux-key-listener"));
        }
    }

    candidates.into_iter().find(|path| is_executable(path))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn combo_to_arg(combo: &HotkeyCombo) -> Result<String> {
    let mut parts = Vec::new();
    if combo.ctrl {
        parts.push("Ctrl");
    }
    if combo.alt {
        parts.push("Alt");
    }
    if combo.shift {
        parts.push("Shift");
    }
    if combo.win {
        parts.push("Super");
    }
    if let Some(code) = combo.key {
        parts.push(
            key_name(code)
                .ok_or_else(|| anyhow!("unsupported key code 0x{code:02X} for Linux hotkey"))?,
        );
    }
    if parts.is_empty() {
        bail!("hotkey combo is empty");
    }
    Ok(parts.join("+"))
}

fn key_name(code: u16) -> Option<&'static str> {
    const LETTERS: [&str; 26] = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
        "S", "T", "U", "V", "W", "X", "Y", "Z",
    ];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    const FUNCTION_KEYS: [&str; 12] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    ];

    match code {
        super::VK_SPACE => Some("Space"),
        super::VK_ENTER => Some("Enter"),
        super::VK_TAB => Some("Tab"),
        super::VK_ESCAPE => Some("Escape"),
        super::VK_BACK => Some("Backspace"),
        0x41..=0x5A => Some(LETTERS[(code - 0x41) as usize]),
        0x30..=0x39 => Some(DIGITS[(code - 0x30) as usize]),
        0x70..=0x7B => Some(FUNCTION_KEYS[(code - 0x70) as usize]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(ctrl: bool, alt: bool, shift: bool, win: bool, key: Option<u16>) -> HotkeyCombo {
        HotkeyCombo {
            ctrl,
            alt,
            shift,
            win,
            key,
        }
    }

    #[test]
    fn default_combo_maps_to_ctrl_alt() {
        assert_eq!(combo_to_arg(&HotkeyCombo::default()).unwrap(), "Ctrl+Alt");
    }

    #[test]
    fn modifier_only_super_combo_maps_to_linux_name() {
        assert_eq!(
            combo_to_arg(&combo(false, false, false, true, None)).unwrap(),
            "Super"
        );
    }

    #[test]
    fn keys_and_function_keys_map_to_evdev_names() {
        assert_eq!(
            combo_to_arg(&combo(true, false, false, false, Some(0x41))).unwrap(),
            "Ctrl+A"
        );
        assert_eq!(
            combo_to_arg(&combo(false, true, false, false, Some(0x70))).unwrap(),
            "Alt+F1"
        );
        assert_eq!(
            combo_to_arg(&combo(true, true, false, false, Some(0x20))).unwrap(),
            "Ctrl+Alt+Space"
        );
    }

    #[test]
    fn enter_and_backspace_map_to_evdev_names() {
        assert_eq!(
            combo_to_arg(&combo(true, false, false, false, Some(0x0D))).unwrap(),
            "Ctrl+Enter"
        );
        assert_eq!(
            combo_to_arg(&combo(false, false, true, false, Some(0x08))).unwrap(),
            "Shift+Backspace"
        );
    }

    #[test]
    fn unknown_key_codes_are_rejected() {
        assert!(combo_to_arg(&combo(true, false, false, false, Some(0xFE))).is_err());
    }

    #[test]
    fn backoff_caps_at_maximum() {
        assert_eq!(backoff(1), Duration::from_secs(2));
        assert_eq!(backoff(4), Duration::from_secs(16));
        assert_eq!(backoff(20), MAX_BACKOFF);
    }
}
