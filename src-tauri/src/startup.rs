//! Launch-at-login, dispatched to the native mechanism for each platform.

#[cfg(not(windows))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use linux as imp;
#[cfg(windows)]
use windows as imp;

use anyhow::Result;

/// Returns the currently registered startup command, if any.
#[allow(dead_code)] // queried in future settings window startup-state display
pub fn registered_command() -> Option<String> {
    imp::registered_command()
}

#[allow(dead_code)] // queried in future settings window startup-state display
pub fn is_enabled() -> bool {
    imp::is_enabled()
}

/// Registers the app to launch minimized at login.
pub fn enable() -> Result<()> {
    imp::enable()
}

/// Removes the startup registration.
pub fn disable() -> Result<()> {
    imp::disable()
}

/// Removes the pre-rename startup registration, if it exists.
pub fn remove_legacy() {
    imp::remove_legacy()
}
