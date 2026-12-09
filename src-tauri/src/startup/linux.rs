//! Launch-at-login via the XDG autostart directory.
//!
//! The desktop entry points at the AppImage when one launched the app, so
//! moving or reinstalling the image updates the command on the next launch.
//! A plain install falls back to the current executable path.
//!
//! The entry also carries `TryExec`, so desktop environments ignore it once the
//! executable is gone (for example after removing the .deb). The file itself is
//! left in place; only the launch is suppressed.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::platform;

const APP_FILE: &str = "diarvox.desktop";
const LEGACY_FILE: &str = "localdictation.desktop";

/// Returns the `Exec=` line from the installed desktop entry, if any.
#[allow(dead_code)] // queried in future settings window startup-state display
pub(crate) fn registered_command() -> Option<String> {
    let path = autostart_path().ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("Exec="))
        .map(str::to_string)
}

#[allow(dead_code)] // queried in future settings window startup-state display
pub(crate) fn is_enabled() -> bool {
    autostart_path().map(|path| path.is_file()).unwrap_or(false)
}

/// Writes `~/.config/autostart/diarvox.desktop`.
pub(crate) fn enable() -> Result<()> {
    let path = autostart_path()?;
    let executable = launch_executable()?;
    write_desktop_file(&path, &executable)
}

/// Removes the startup entry. Missing files are already disabled.
pub(crate) fn disable() -> Result<()> {
    remove_file(&autostart_path()?)
}

/// Removes the pre-rename startup entry, if it exists. Best-effort.
pub(crate) fn remove_legacy() {
    let Ok(path) = autostart_path() else {
        return;
    };
    let _ = remove_file(&path.with_file_name(LEGACY_FILE));
}

fn autostart_path() -> Result<PathBuf> {
    let config = platform::config_dir()?;
    Ok(autostart_dir(&config).join(APP_FILE))
}

fn autostart_dir(config_dir: &Path) -> PathBuf {
    config_dir.with_file_name("autostart")
}

fn launch_executable() -> Result<PathBuf> {
    if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(appimage));
    }
    std::env::current_exe().context("failed to get current executable path")
}

fn write_desktop_file(path: &Path, executable: &Path) -> Result<()> {
    let parent = path.parent().context("autostart path has no parent")?;
    std::fs::create_dir_all(parent).context("failed to create the autostart directory")?;

    let temp = path.with_extension("desktop.tmp");
    std::fs::write(&temp, desktop_entry(executable)).context("failed to write autostart entry")?;
    std::fs::rename(&temp, path).context("failed to install autostart entry")?;
    Ok(())
}

fn desktop_entry(executable: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Diarvox\n\
         Exec={} --minimized\n\
         TryExec={}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        quote_exec_arg(&executable.to_string_lossy()),
        executable.to_string_lossy()
    )
}

/// Quotes one `Exec=` argument per the Desktop Entry spec.
fn quote_exec_arg(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}

fn remove_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("failed to remove {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch_dir(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "diarvox-autostart-test-{}-{unique}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("failed to create scratch dir");
        dir
    }

    #[test]
    fn desktop_entry_should_quote_the_executable_and_pass_minimized() {
        let entry = desktop_entry(Path::new("/opt/Diarvox"));

        assert!(entry.contains("Exec=\"/opt/Diarvox\" --minimized"));
        assert!(entry.contains("TryExec=/opt/Diarvox"));
        assert!(entry.contains("[Desktop Entry]"));
        assert!(entry.contains("Type=Application"));
    }

    #[test]
    fn desktop_entry_should_add_unquoted_try_exec_for_paths_with_spaces() {
        let entry = desktop_entry(Path::new("/opt/My Apps/Diarvox"));

        assert!(entry
            .lines()
            .any(|line| line == "TryExec=/opt/My Apps/Diarvox"));
    }

    #[test]
    fn desktop_entry_should_escape_shell_sensitive_characters() {
        let entry = desktop_entry(Path::new("/opt/$HOME/`app`/50%/\"quoted\""));

        assert!(entry.contains(r#"/opt/\$HOME/\`app\`/50%%/\"quoted\""#));
    }

    #[test]
    fn autostart_dir_should_replace_the_app_config_folder() {
        let dir = autostart_dir(Path::new("/tmp/xdg/Diarvox"));

        assert_eq!(dir, PathBuf::from("/tmp/xdg/autostart"));
    }

    #[test]
    fn enable_should_create_the_entry_and_disable_should_remove_it() {
        let root = scratch_dir("round-trip");
        let path = autostart_dir(&root.join("Diarvox")).join(APP_FILE);

        write_desktop_file(&path, Path::new("/opt/Diarvox")).unwrap();
        assert!(path.is_file());
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("Exec=\"/opt/Diarvox\" --minimized"));

        remove_file(&path).unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disable_should_treat_a_missing_entry_as_disabled() {
        let root = scratch_dir("missing");
        let path = root.join("diarvox.desktop");

        assert!(remove_file(&path).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }
}
