//! Diarvox Linux hotkey helper.
//!
//! Reads every readable `/dev/input/event*` keyboard and writes only combo
//! transitions to stdout: `READY`, `NO_PERMISSION`, `KEY_DOWN`, `KEY_UP`.
//! It never injects input, opens a network socket, or logs keystrokes.

#![forbid(unsafe_code)]

mod combo;
#[cfg(target_os = "linux")]
mod devices;

use std::env;
use std::ffi::OsStr;
use std::process;

use combo::Combo;

fn main() {
    let combo = parse_args();

    #[cfg(target_os = "linux")]
    if let Err(err) = devices::run(combo) {
        eprintln!("error: {err}");
        process::exit(1);
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = combo;
        eprintln!("error: linux-key-listener only runs on Linux");
        process::exit(1);
    }
}

fn parse_args() -> Combo {
    let mut args = env::args_os();
    let program = args
        .next()
        .unwrap_or_else(|| OsStr::new("linux-key-listener").to_os_string());
    let Some(combo_arg) = args.next() else {
        usage(&program);
    };

    if args.next().is_some() {
        eprintln!("error: expected exactly one combo argument");
        usage(&program);
    }

    let Some(combo_text) = combo_arg.to_str() else {
        eprintln!("error: combo must be valid UTF-8");
        process::exit(1);
    };

    match Combo::parse(combo_text) {
        Ok(combo) => combo,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(1);
        }
    }
}

fn usage(program: &OsStr) -> ! {
    let name = program.to_string_lossy();
    eprintln!("Usage: {name} <combo>");
    eprintln!("Examples:");
    eprintln!("  {name} Ctrl+Alt");
    eprintln!("  {name} Ctrl+Alt+A");
    eprintln!("  {name} Super");
    eprintln!("  {name} Alt+F1");
    process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_should_accept_the_default_combo() {
        assert!(Combo::parse("Ctrl+Alt").unwrap().ctrl);
    }

    #[test]
    fn parse_should_accept_a_function_key_combo() {
        assert_eq!(Combo::parse("Alt+F1").unwrap().key, Some(combo::Key::F1));
    }
}
