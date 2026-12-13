//! Windows paste: simulate the platform paste shortcut with enigo.

use anyhow::{Context, Result};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

use crate::paste::PasteOutcome;
use crate::platform::{paste_modifier, PasteModifier};

pub(super) fn paste() -> Result<PasteOutcome> {
    let mut enigo = Enigo::new(&Settings::default()).context("failed to init enigo")?;
    let modifier = match paste_modifier() {
        PasteModifier::Control => Key::Control,
        PasteModifier::Meta => Key::Meta,
    };
    enigo
        .key(modifier, Direction::Press)
        .context("failed to press the paste modifier")?;
    enigo
        .key(Key::V, Direction::Click)
        .context("failed to press V")?;
    enigo
        .key(modifier, Direction::Release)
        .context("failed to release the paste modifier")?;
    Ok(PasteOutcome::RestoreClipboard)
}
