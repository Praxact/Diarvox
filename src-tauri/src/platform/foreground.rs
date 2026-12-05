//! Focused-window capture/restore used before pasting a transcript.
//!
//! The overlay can take focus while dictation runs, so the daemon remembers the
//! window that had focus before recording and restores it before the paste.

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct ForegroundWindow(HWND);

    pub(crate) fn current_foreground() -> Option<ForegroundWindow> {
        // SAFETY: GetForegroundWindow only reads the current desktop state.
        let window = unsafe { GetForegroundWindow() };
        (window.0 != 0).then_some(ForegroundWindow(window))
    }

    pub(crate) fn restore_foreground(window: ForegroundWindow) {
        // SAFETY: the handle came from GetForegroundWindow during this session.
        let _ = unsafe { SetForegroundWindow(window.0) };
    }
}

#[cfg(not(windows))]
mod imp {
    /// The Linux overlay is created with `focus: false`, so it never steals the
    /// target app's focus and there is nothing to restore before pasting.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct ForegroundWindow;

    pub(crate) fn current_foreground() -> Option<ForegroundWindow> {
        None
    }

    pub(crate) fn restore_foreground(_window: ForegroundWindow) {}
}

pub(crate) use imp::{current_foreground, restore_foreground, ForegroundWindow};
