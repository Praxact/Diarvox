//! Platform paths and small desktop affordances shared by the app.
//!
//! Data files stay under one app-named directory on every OS so settings,
//! history, and caches never depend on a Windows-only environment variable.

use anyhow::{Context, Result};
use std::path::PathBuf;

mod foreground;
mod single_instance;

pub(crate) use foreground::{current_foreground, restore_foreground, ForegroundWindow};
pub(crate) use single_instance::{ensure_single_instance, start_single_instance_listener};

const APP_DIR: &str = "Diarvox";

/// Per-user data directory: `%APPDATA%\Diarvox` on Windows and
/// `$XDG_DATA_HOME/Diarvox` (or `~/.local/share/Diarvox`) on Linux.
pub(crate) fn data_dir() -> Result<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    data_dir_from(base, home_dir())
}

/// Per-user config directory. Windows uses the same roaming directory as
/// data; Linux uses `$XDG_CONFIG_HOME/Diarvox` or `~/.config/Diarvox`.
#[allow(dead_code)] // Linux autostart uses this; later platform phases reuse it.
pub(crate) fn config_dir() -> Result<PathBuf> {
    config_dir_from(
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        home_dir(),
    )
}

/// Per-user cache directory. Windows uses `%LOCALAPPDATA%\Diarvox`; Linux uses
/// `$XDG_CACHE_HOME/Diarvox` or `~/.cache/Diarvox`.
#[allow(dead_code)] // Reserved for the cache paths introduced by later phases.
pub(crate) fn cache_dir() -> Result<PathBuf> {
    cache_dir_from(
        std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from),
        home_dir(),
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
    )
}

/// The native filename for a sidecar executable. Tauri sidecars keep the same
/// logical name on every platform; only Windows appends `.exe`.
pub(crate) fn executable_name(base: &str) -> String {
    executable_name_for(base, cfg!(windows))
}

/// The modifier held while pasting transcribed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PasteModifier {
    Control,
    Meta,
}

#[allow(dead_code)] // Phase 2 Linux paste uses this; Windows paste already does.
pub(crate) fn paste_modifier() -> PasteModifier {
    if cfg!(target_os = "macos") {
        PasteModifier::Meta
    } else {
        PasteModifier::Control
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(windows)]
fn data_dir_from(appdata: Option<PathBuf>, _home: Option<PathBuf>) -> Result<PathBuf> {
    let base = appdata.context("APPDATA is not set")?;
    Ok(base.join(APP_DIR))
}

#[cfg(windows)]
fn config_dir_from(_xdg_config_home: Option<PathBuf>, _home: Option<PathBuf>) -> Result<PathBuf> {
    data_dir()
}

#[cfg(windows)]
fn cache_dir_from(
    _xdg_cache_home: Option<PathBuf>,
    _home: Option<PathBuf>,
    local_appdata: Option<PathBuf>,
) -> Result<PathBuf> {
    let base = local_appdata
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .context("LOCALAPPDATA and APPDATA are not set")?;
    Ok(base.join(APP_DIR))
}

#[cfg(not(windows))]
fn data_dir_from(xdg_data_home: Option<PathBuf>, home: Option<PathBuf>) -> Result<PathBuf> {
    let base = xdg_dir(xdg_data_home, home, ".local/share")?;
    Ok(base.join(APP_DIR))
}

#[cfg(not(windows))]
fn config_dir_from(xdg_config_home: Option<PathBuf>, home: Option<PathBuf>) -> Result<PathBuf> {
    let base = xdg_dir(xdg_config_home, home, ".config")?;
    Ok(base.join(APP_DIR))
}

#[cfg(not(windows))]
fn cache_dir_from(
    xdg_cache_home: Option<PathBuf>,
    home: Option<PathBuf>,
    _local_appdata: Option<PathBuf>,
) -> Result<PathBuf> {
    let base = xdg_dir(xdg_cache_home, home, ".cache")?;
    Ok(base.join(APP_DIR))
}

#[cfg(not(windows))]
fn xdg_dir(configured: Option<PathBuf>, home: Option<PathBuf>, fallback: &str) -> Result<PathBuf> {
    configured
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|path| path.join(fallback)))
        .context("XDG directory and HOME are not set")
}

fn executable_name_for(base: &str, windows: bool) -> String {
    if windows {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_name_should_add_the_extension_only_on_windows() {
        assert_eq!(executable_name_for("whisper-cli", true), "whisper-cli.exe");
        assert_eq!(executable_name_for("whisper-cli", false), "whisper-cli");
    }

    #[test]
    fn paste_modifier_should_match_the_platform_shortcut() {
        let expected = if cfg!(target_os = "macos") {
            PasteModifier::Meta
        } else {
            PasteModifier::Control
        };

        assert_eq!(paste_modifier(), expected);
    }

    #[cfg(windows)]
    #[test]
    fn data_dir_should_append_the_app_name_to_appdata() {
        let path = data_dir_from(Some(PathBuf::from(r"C:\Users\test\AppData\Roaming")), None)
            .expect("APPDATA fixture");

        assert_eq!(
            path,
            PathBuf::from(r"C:\Users\test\AppData\Roaming\Diarvox")
        );
    }

    #[cfg(windows)]
    #[test]
    fn data_dir_should_fail_without_appdata() {
        let error = data_dir_from(None, None).expect_err("missing APPDATA");

        assert!(error.to_string().contains("APPDATA"));
    }

    #[cfg(not(windows))]
    #[test]
    fn data_dir_should_use_xdg_data_home() {
        let path = data_dir_from(
            Some(PathBuf::from("/tmp/xdg-data")),
            Some(PathBuf::from("/home/test")),
        )
        .expect("XDG fixture");

        assert_eq!(path, PathBuf::from("/tmp/xdg-data/Diarvox"));
    }

    #[cfg(not(windows))]
    #[test]
    fn data_dir_should_fall_back_to_home_local_share() {
        let path = data_dir_from(None, Some(PathBuf::from("/home/test"))).expect("HOME fixture");

        assert_eq!(path, PathBuf::from("/home/test/.local/share/Diarvox"));
    }

    #[cfg(not(windows))]
    #[test]
    fn data_dir_should_ignore_a_relative_xdg_override() {
        let path = data_dir_from(
            Some(PathBuf::from("relative/data")),
            Some(PathBuf::from("/home/test")),
        )
        .expect("HOME fixture");

        assert_eq!(path, PathBuf::from("/home/test/.local/share/Diarvox"));
    }
}
