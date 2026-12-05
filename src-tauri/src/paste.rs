//! Clipboard + simulated paste — spec §3.4.
//!
//! Save prior plain-text clipboard, set clipboard to the cleaned text, invoke
//! the platform paste shortcut, wait for the target to consume it, then restore
//! the original clipboard so the user's copied content is not silently lost.

#[cfg(not(windows))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use linux as imp;
#[cfg(windows)]
use windows as imp;

use anyhow::{Context, Result};
use std::time::Duration;

/// Time for the focused app to consume the pasted text before we restore the
/// clipboard (spec: ~200-300ms).
const RESTORE_DELAY: Duration = Duration::from_millis(250);

/// Pastes `text` at the current cursor via the platform clipboard shortcut.
///
/// If the prior clipboard wasn't plain text (image, rich format, or a read
/// error), we skip restore rather than corrupting it — per spec: "just don't
/// restore if the original wasn't plain text you can read back safely."
pub fn inject_text(text: &str) -> Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("refusing to paste empty text");
    }

    let mut clipboard = arboard::Clipboard::new().context("failed to open clipboard")?;

    let previous = clipboard.get_text().ok();
    clipboard
        .set_text(text.to_string())
        .context("failed to set clipboard text")?;

    imp::paste()?;

    std::thread::sleep(RESTORE_DELAY);

    if let Some(prev) = previous {
        if let Err(error) = clipboard.set_text(prev) {
            eprintln!("warning: failed to restore clipboard: {error}");
        }
    }

    Ok(())
}
