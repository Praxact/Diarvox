//! Linux evdev discovery, hotplug, and key-event reading.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use evdev::{Device, EventType, KeyCode};

use crate::combo::{Combo, StateMachine, Transition};

const INPUT_DIR: &str = "/dev/input";
const RESCAN_INTERVAL: Duration = Duration::from_millis(500);
// `SYN_DROPPED` in linux/input-event-codes.h.
const SYN_DROPPED: u16 = 3;

pub fn run(combo: Combo) -> io::Result<()> {
    let mut devices = HashMap::new();
    let mut state = StateMachine::new(combo);
    let mut permission_errors = scan(&mut devices)?;
    let mut no_permission_reported = false;

    if devices.is_empty() {
        if permission_errors > 0 {
            emit("NO_PERMISSION")?;
            no_permission_reported = true;
        } else {
            eprintln!("no keyboard devices found; waiting for hotplug");
        }
    }

    emit("READY")?;

    loop {
        let mut lost_device = false;
        let paths: Vec<PathBuf> = devices.keys().cloned().collect();
        for path in paths {
            let Some(device) = devices.get_mut(&path) else {
                continue;
            };
            match read_device(device, &mut state) {
                Ok(()) => {}
                Err(err) if is_transient(&err) => {}
                Err(err) => {
                    eprintln!("stopped monitoring {}: {err}", path.display());
                    devices.remove(&path);
                    lost_device = true;
                }
            }
        }

        if lost_device {
            if let Some(Transition::KeyUp) = state.reset() {
                emit(Transition::KeyUp.line())?;
            }
        }

        thread::sleep(RESCAN_INTERVAL);
        permission_errors = scan(&mut devices)?;

        if devices.is_empty() {
            if permission_errors > 0 && !no_permission_reported {
                emit("NO_PERMISSION")?;
                no_permission_reported = true;
            } else if permission_errors == 0 {
                no_permission_reported = false;
            }
        } else {
            no_permission_reported = false;
        }
    }
}

fn read_device(device: &mut Device, state: &mut StateMachine) -> io::Result<()> {
    for event in device.fetch_events()? {
        if event.event_type() == EventType::SYNCHRONIZATION && event.code() == SYN_DROPPED {
            if let Some(Transition::KeyUp) = state.reset() {
                emit(Transition::KeyUp.line())?;
            }
            continue;
        }

        if event.event_type() != EventType::KEY {
            continue;
        }

        if let Some(transition) = state.handle(event.code(), event.value()) {
            emit(transition.line())?;
        }
    }
    Ok(())
}

/// Opens newly available keyboards and returns the number of `/dev/input`
/// entries that were rejected because the user lacks permission.
fn scan(devices: &mut HashMap<PathBuf, Device>) -> io::Result<usize> {
    let entries = match fs::read_dir(INPUT_DIR) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            eprintln!("{INPUT_DIR} does not exist; waiting for hotplug");
            return Ok(0);
        }
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
            eprintln!("permission denied: {INPUT_DIR}");
            return Ok(1);
        }
        Err(err) => return Err(err),
    };

    let mut permission_errors = 0;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                eprintln!("failed to read an {INPUT_DIR} entry: {err}");
                continue;
            }
        };

        if !entry.file_name().to_string_lossy().starts_with("event") {
            continue;
        }

        let path = entry.path();
        if devices.contains_key(&path) {
            continue;
        }

        match Device::open(&path) {
            Ok(device) if is_keyboard(&device) => match device.set_nonblocking(true) {
                Ok(()) => {
                    let name = device.name().unwrap_or("unknown keyboard");
                    eprintln!("monitoring {name} ({})", path.display());
                    devices.insert(path, device);
                }
                Err(err) => eprintln!("cannot monitor {}: {err}", path.display()),
            },
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                permission_errors += 1;
                eprintln!("permission denied: {}", path.display());
            }
            Err(err) => eprintln!("skipped {}: {err}", path.display()),
        }
    }

    Ok(permission_errors)
}

fn is_keyboard(device: &Device) -> bool {
    device.supported_events().contains(EventType::KEY)
        && device
            .supported_keys()
            .is_some_and(|keys| keys.contains(KeyCode::KEY_A))
}

fn is_transient(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

fn emit(line: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{line}")?;
    stdout.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_transient_should_accept_would_block_and_interrupted() {
        assert!(is_transient(&io::Error::from(io::ErrorKind::WouldBlock)));
        assert!(is_transient(&io::Error::from(io::ErrorKind::Interrupted)));
    }

    #[test]
    fn is_transient_should_reject_device_loss() {
        assert!(!is_transient(&io::Error::from(io::ErrorKind::NotFound)));
    }

    #[test]
    fn is_transient_should_reject_permission_denied() {
        assert!(!is_transient(&io::Error::from(
            io::ErrorKind::PermissionDenied
        )));
    }

    #[test]
    fn input_dir_should_be_the_linux_evdev_directory() {
        assert_eq!(
            std::path::Path::new(INPUT_DIR),
            std::path::Path::new("/dev/input")
        );
    }
}
