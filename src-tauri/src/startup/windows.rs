//! Launch-at-login via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! Registry-based startup needs no admin rights and is the simplest Windows
//! "run at login" mechanism (the spec explicitly prefers it over a Scheduled
//! Task). The daemon registers `<exe> --minimized` so a login-triggered start
//! doesn't flash a window.

use anyhow::{Context, Result};
use windows::core::PCWSTR;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SAM_FLAGS, REG_SZ,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "Diarvox";
const LEGACY_VALUE_NAME: &str = "LocalDictation";

/// Wide-string helper for the windows crate (null-terminated).
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn open_run_key(sam: REG_SAM_FLAGS) -> Result<HKEY> {
    let sub = to_wide(RUN_KEY);
    let mut key = HKEY::default();
    let ret = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, sam, &mut key) };
    if ret != WIN32_ERROR(0) {
        anyhow::bail!("RegOpenKeyExW failed with {ret:?}");
    }
    Ok(key)
}

/// Returns the currently registered startup command, if any.
#[allow(dead_code)] // queried in future settings window startup-state display
pub(crate) fn registered_command() -> Option<String> {
    let key = open_run_key(KEY_QUERY_VALUE).ok()?;
    let name = to_wide(VALUE_NAME);
    // First call queries the size.
    let mut data: Vec<u8> = Vec::new();
    let mut size: u32 = 0;
    let ret = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
    };
    if ret != WIN32_ERROR(0) {
        unsafe { RegCloseKey(key) };
        return None;
    }
    data.resize(size as usize, 0);
    let ret = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            None,
            Some(data.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe { RegCloseKey(key) };
    if ret != WIN32_ERROR(0) {
        return None;
    }
    // Data is UTF-16LE, may include trailing NUL.
    let u16s: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16(&u16s).ok()
}

#[allow(dead_code)] // queried in future settings window startup-state display
pub(crate) fn is_enabled() -> bool {
    registered_command().is_some()
}

/// Registers `<exe> --minimized` in HKCU Run.
pub(crate) fn enable() -> Result<()> {
    let exe = std::env::current_exe().context("failed to get current exe path")?;
    let cmd = format!("\"{}\" --minimized", exe.display());
    let key = open_run_key(KEY_SET_VALUE)?;
    let name = to_wide(VALUE_NAME);
    let value = to_wide(&cmd);
    let bytes: Vec<u8> = value.iter().flat_map(|u| u.to_le_bytes()).collect();
    let ret = unsafe {
        RegSetValueExW(
            key,
            PCWSTR(name.as_ptr()),
            0,
            REG_SZ,
            Some(bytes.as_slice()),
        )
    };
    unsafe { RegCloseKey(key) };
    if ret != WIN32_ERROR(0) {
        anyhow::bail!("RegSetValueExW failed with {ret:?}");
    }
    Ok(())
}

/// Removes the startup registration.
pub(crate) fn disable() -> Result<()> {
    let key = open_run_key(KEY_SET_VALUE)?;
    let name = to_wide(VALUE_NAME);
    let ret = unsafe { RegDeleteValueW(key, PCWSTR(name.as_ptr())) };
    unsafe { RegCloseKey(key) };
    if ret != WIN32_ERROR(0) {
        anyhow::bail!("RegDeleteValueW failed with {ret:?}");
    }
    Ok(())
}

/// Removes the pre-rename startup registration, if it exists. Best-effort:
/// a missing value or key is not an error, and startup continues.
pub(crate) fn remove_legacy() {
    let Ok(key) = open_run_key(KEY_SET_VALUE) else {
        return;
    };
    let name = to_wide(LEGACY_VALUE_NAME);
    unsafe { RegDeleteValueW(key, PCWSTR(name.as_ptr())) };
    unsafe { RegCloseKey(key) };
}
