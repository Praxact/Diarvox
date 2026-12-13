//! Clipboard + simulated paste - spec §3.4.
//!
//! Save prior plain-text clipboard, set clipboard to the cleaned text, invoke
//! the platform paste shortcut, then restore the original clipboard only when
//! the user opted in and the platform injector reported a verified paste.
//! If paste success cannot be verified, keep the transcript on the clipboard
//! instead of risking a silent wipe.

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

/// Whether the platform injector's success is trustworthy enough to restore
/// the previous clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PasteOutcome {
    /// The injector reported a successful paste; the caller may restore.
    RestoreClipboard,
    /// The injector may have pasted, but success could not be verified. Keep
    /// the transcript on the clipboard so a failed paste does not lose it.
    #[cfg_attr(windows, allow(dead_code))]
    KeepClipboard,
}

impl PasteOutcome {
    fn should_restore_clipboard(self) -> bool {
        matches!(self, Self::RestoreClipboard)
    }
}

/// Pastes `text` at the current cursor via the platform clipboard shortcut.
///
/// If the prior clipboard wasn't plain text (image, rich format, or a read
/// error), we skip restore rather than corrupting it - per spec: "just don't
/// restore if the original wasn't plain text you can read back safely."
pub fn inject_text(text: &str, restore_clipboard: bool) -> Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("refusing to paste empty text");
    }

    let mut clipboard = arboard::Clipboard::new().context("failed to open clipboard")?;

    let previous = if restore_clipboard {
        clipboard.get_text().ok()
    } else {
        None
    };
    clipboard
        .set_text(text.to_string())
        .context("failed to set clipboard text")?;

    let outcome = imp::paste()?;

    if restore_clipboard && outcome.should_restore_clipboard() {
        std::thread::sleep(RESTORE_DELAY);

        if let Some(prev) = previous {
            if let Err(error) = clipboard.set_text(prev) {
                eprintln!("warning: failed to restore clipboard: {error}");
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_clipboard_outcome_should_not_restore() {
        assert!(!PasteOutcome::KeepClipboard.should_restore_clipboard());
    }

    #[test]
    fn restore_clipboard_outcome_should_restore() {
        assert!(PasteOutcome::RestoreClipboard.should_restore_clipboard());
    }
}
