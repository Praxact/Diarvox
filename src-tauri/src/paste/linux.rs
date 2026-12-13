//! Linux text injection through an available virtual-keyboard tool.
//!
//! Wayland has no single cross-compositor paste command, so Diarvox picks the
//! first working option: wtype on wlroots, ydotool with a running daemon, then
//! xdotool on X11 only. xdotool can silently succeed without pasting into a
//! native Wayland window, so it is never used when the session is Wayland.

use super::PasteOutcome;
use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const TOOL_TIMEOUT: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionType {
    X11,
    Wayland { wlroots: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PasteTool {
    Wtype,
    Ydotool,
    Xdotool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AvailableTools {
    wtype: bool,
    ydotool: bool,
    ydotool_daemon: bool,
    xdotool: bool,
}

pub(crate) fn paste() -> Result<PasteOutcome> {
    let session = session_type();
    let tools = AvailableTools {
        wtype: command_exists("wtype"),
        ydotool: command_exists("ydotool"),
        ydotool_daemon: ydotool_daemon_running(),
        xdotool: command_exists("xdotool"),
    };

    let Some(tool) = select_tool(session, tools) else {
        bail!(
            "no Linux paste tool found. On Wayland, install ydotool and run \
             ydotoold (or wtype on wlroots). xdotool is only used on X11."
        );
    };

    let result = match tool {
        PasteTool::Wtype => run("wtype", &["-M", "ctrl", "-k", "v", "-m", "ctrl"]),
        PasteTool::Ydotool => run_ydotool(),
        PasteTool::Xdotool => run_xdotool(),
    };
    result
        .map(|()| match tool {
            // xdotool can exit successfully when XWayland has no focused
            // window or the focused window is a native Wayland surface, so
            // keep the transcript on the clipboard instead of restoring it.
            PasteTool::Xdotool => PasteOutcome::KeepClipboard,
            PasteTool::Wtype | PasteTool::Ydotool => PasteOutcome::RestoreClipboard,
        })
        .with_context(|| {
            format!("paste with {tool:?} failed; the transcript is still on the clipboard")
        })
}

fn select_tool(session: SessionType, tools: AvailableTools) -> Option<PasteTool> {
    if matches!(session, SessionType::Wayland { wlroots: true }) && tools.wtype {
        Some(PasteTool::Wtype)
    } else if tools.ydotool && tools.ydotool_daemon {
        Some(PasteTool::Ydotool)
    } else if matches!(session, SessionType::X11) && tools.xdotool {
        Some(PasteTool::Xdotool)
    } else {
        None
    }
}

fn run_ydotool() -> Result<()> {
    if let Err(error) = run("ydotool", &["key", "ctrl+v"]) {
        eprintln!("ydotool key ctrl+v failed ({error:#}); retrying with key codes");
        run("ydotool", &["key", "29:1", "47:1", "47:0", "29:0"]).context("is ydotoold running?")?;
    }
    Ok(())
}

fn run_xdotool() -> Result<()> {
    run("xdotool", &["getactivewindow"]).context("no focused X11 window")?;
    run("xdotool", &["key", "--clearmodifiers", "ctrl+v"])
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    let output = run_with_timeout(program, args)?;
    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    if detail.is_empty() {
        bail!("{program} exited with {}", output.status);
    }
    bail!("{program}: {detail}")
}

fn run_with_timeout(program: &str, args: &[&str]) -> Result<Output> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("start {program}"))?;

    let deadline = Instant::now() + TOOL_TIMEOUT;
    loop {
        if child.try_wait()?.is_some() {
            return child
                .wait_with_output()
                .with_context(|| format!("collect {program} output"));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{program} timed out after {}s", TOOL_TIMEOUT.as_secs());
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn command_exists(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| is_executable(&dir.join(name)))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn session_type() -> SessionType {
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let wayland = session_type.eq_ignore_ascii_case("wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some();
    if wayland {
        SessionType::Wayland {
            wlroots: wlroots_session(),
        }
    } else {
        SessionType::X11
    }
}

fn wlroots_session() -> bool {
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let wayland = session_type.eq_ignore_ascii_case("wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some();
    let desktop = format!(
        "{} {} {}",
        std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        std::env::var("XDG_SESSION_DESKTOP").unwrap_or_default(),
        std::env::var("DESKTOP_SESSION").unwrap_or_default(),
    )
    .to_lowercase();
    let sway = std::env::var_os("SWAYSOCK").is_some();
    let hyprland = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some();

    is_wlroots_session(wayland, &desktop, sway, hyprland)
}

fn is_wlroots_session(wayland: bool, desktop: &str, sway: bool, hyprland: bool) -> bool {
    if !wayland {
        return false;
    }
    sway || hyprland
        || [
            "sway", "hyprland", "river", "wayfire", "labwc", "dwl", "wlroots",
        ]
        .iter()
        .any(|name| desktop.contains(name))
}

fn ydotool_daemon_running() -> bool {
    if let Some(socket) = std::env::var_os("YDOTOOL_SOCKET") {
        return Path::new(&socket).exists();
    }

    let mut sockets = Vec::new();
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        sockets.push(std::path::PathBuf::from(runtime).join(".ydotool_socket"));
    }
    sockets.push(std::path::PathBuf::from("/tmp/.ydotool_socket"));
    sockets.push(std::path::PathBuf::from("/tmp/ydotool_socket"));
    if sockets.iter().any(|socket| socket.exists()) {
        return true;
    }

    Command::new("pidof")
        .arg("ydotoold")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools(wtype: bool, ydotool: bool, daemon: bool, xdotool: bool) -> AvailableTools {
        AvailableTools {
            wtype,
            ydotool,
            ydotool_daemon: daemon,
            xdotool,
        }
    }

    #[test]
    fn wlroots_prefers_wtype() {
        assert_eq!(
            select_tool(
                SessionType::Wayland { wlroots: true },
                tools(true, true, true, true)
            ),
            Some(PasteTool::Wtype)
        );
    }

    #[test]
    fn non_wlroots_skips_wtype() {
        assert_eq!(
            select_tool(
                SessionType::Wayland { wlroots: false },
                tools(true, true, true, true)
            ),
            Some(PasteTool::Ydotool)
        );
    }

    #[test]
    fn ydotool_requires_its_daemon() {
        assert_eq!(
            select_tool(
                SessionType::Wayland { wlroots: false },
                tools(false, true, false, false)
            ),
            None
        );
        assert_eq!(
            select_tool(
                SessionType::Wayland { wlroots: false },
                tools(false, true, true, false)
            ),
            Some(PasteTool::Ydotool)
        );
    }

    #[test]
    fn wayland_never_falls_back_to_xdotool() {
        assert_eq!(
            select_tool(
                SessionType::Wayland { wlroots: false },
                tools(false, false, false, true)
            ),
            None
        );
        assert_eq!(
            select_tool(
                SessionType::Wayland { wlroots: true },
                tools(false, false, false, true)
            ),
            None
        );
    }

    #[test]
    fn x11_falls_back_to_xdotool() {
        assert_eq!(
            select_tool(SessionType::X11, tools(false, false, false, true)),
            Some(PasteTool::Xdotool)
        );
    }

    #[test]
    fn wlroots_detection_requires_wayland_and_a_known_compositor() {
        assert!(is_wlroots_session(true, "sway", false, false));
        assert!(is_wlroots_session(true, "", true, false));
        assert!(is_wlroots_session(true, "", false, true));
        assert!(!is_wlroots_session(false, "sway", true, true));
        assert!(!is_wlroots_session(true, "gnome", false, false));
    }
}
