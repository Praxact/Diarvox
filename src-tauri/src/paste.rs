//! Clipboard + simulated paste — spec §3.4.
//!
//! Recommended approach (matches Wispr Flow): save prior plain-text clipboard,
//! set clipboard to the cleaned text, simulate Ctrl+V into the focused app,
//! wait ~250ms for the target to consume the paste, then restore the original
//! clipboard so we don't silently wipe what the user had copied.

use anyhow::{Context, Result};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::time::Duration;

/// Time for the focused app to consume the pasted text before we restore the
/// clipboard (spec: ~200-300ms).
const RESTORE_DELAY: Duration = Duration::from_millis(250);

/// Pastes `text` at the current cursor via clipboard + Ctrl+V, restoring the
/// user's previous clipboard content afterwards.
///
/// If the prior clipboard wasn't plain text (image, rich format, or a read
/// error), we skip restore rather than corrupting it — per spec: "just don't
/// restore if the original wasn't plain text you can read back safely."
pub fn inject_text(text: &str) -> Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("refusing to paste empty text");
    }

    let mut clipboard = arboard::Clipboard::new().context("failed to open clipboard")?;

    // 1. Save prior plain-text clipboard (None => non-text/read error => skip restore).
    let previous = clipboard.get_text().ok();

    // 2. Put cleaned text on the clipboard.
    clipboard
        .set_text(text.to_string())
        .context("failed to set clipboard text")?;

    // 3. Simulate Ctrl+V into whatever app has focus (enigo wraps SendInput).
    let mut enigo = Enigo::new(&Settings::default()).context("failed to init enigo")?;
    enigo
        .key(Key::Control, Direction::Press)
        .context("failed to press Ctrl")?;
    enigo
        .key(Key::V, Direction::Click)
        .context("failed to press V")?;
    enigo
        .key(Key::Control, Direction::Release)
        .context("failed to release Ctrl")?;

    // 4. Give the target app time to consume the paste.
    std::thread::sleep(RESTORE_DELAY);

    // 5. Restore prior clipboard (best-effort — never fail the pipeline on restore).
    if let Some(prev) = previous {
        if let Err(e) = clipboard.set_text(prev) {
            eprintln!("warning: failed to restore clipboard: {e}");
        }
    }

    Ok(())
}
