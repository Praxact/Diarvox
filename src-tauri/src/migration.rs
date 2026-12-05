//! One-time copy of pre-rename local data.
//!
//! The app's data directory was previously `%APPDATA%\LocalDictation`.
//! Renaming the data directory must not strand settings or history, so startup
//! copies the legacy files into `%APPDATA%\Diarvox` when the destination file
//! is absent. The legacy files are never deleted, so an interrupted migration
//! can be retried safely.

use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

const LEGACY_DIR: &str = "LocalDictation";
#[cfg(test)]
const DATA_DIR: &str = "Diarvox";
const DATA_FILES: [&str; 2] = ["settings.json", "history.json"];

/// Copies legacy settings and history into the current data directory.
/// Best-effort: startup continues with defaults when the copy fails.
pub(crate) fn migrate_legacy_data() {
    let Ok(target) = crate::platform::data_dir() else {
        return;
    };
    let Some(base) = target.parent() else {
        return;
    };
    migrate_from(&base.join(LEGACY_DIR), &target);
}

fn migrate_from(legacy: &Path, target: &Path) {
    if !legacy.is_dir() {
        return;
    }
    for file in DATA_FILES {
        copy_if_absent(&legacy.join(file), &target.join(file));
    }
}

fn copy_if_absent(source: &Path, destination: &Path) {
    if destination.exists() || !source.is_file() {
        return;
    }
    let Some(parent) = destination.parent() else {
        return;
    };
    if let Err(error) = std::fs::create_dir_all(parent) {
        eprintln!("migration: failed to create {}: {error}", parent.display());
        return;
    }
    if let Err(error) = std::fs::copy(source, destination) {
        eprintln!(
            "migration: failed to copy {} to {}: {error}",
            source.display(),
            destination.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch_dir(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "diarvox-migration-test-{}-{unique}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("failed to create scratch dir");
        dir
    }

    #[test]
    fn migrate_should_copy_legacy_settings_and_history() {
        let root = scratch_dir("copies");
        let legacy = root.join(LEGACY_DIR);
        let target = root.join(DATA_DIR);
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("settings.json"), "legacy settings").unwrap();
        std::fs::write(legacy.join("history.json"), "legacy history").unwrap();

        migrate_from(&legacy, &target);

        assert_eq!(
            std::fs::read_to_string(target.join("settings.json")).unwrap(),
            "legacy settings"
        );
        assert_eq!(
            std::fs::read_to_string(target.join("history.json")).unwrap(),
            "legacy history"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn migrate_should_not_overwrite_an_existing_destination() {
        let root = scratch_dir("keeps-new");
        let legacy = root.join(LEGACY_DIR);
        let target = root.join(DATA_DIR);
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(legacy.join("settings.json"), "legacy").unwrap();
        std::fs::write(target.join("settings.json"), "current").unwrap();

        migrate_from(&legacy, &target);

        assert_eq!(
            std::fs::read_to_string(target.join("settings.json")).unwrap(),
            "current"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn migrate_should_skip_when_the_legacy_directory_is_absent() {
        let root = scratch_dir("absent");
        let legacy = root.join(LEGACY_DIR);
        let target = root.join(DATA_DIR);

        migrate_from(&legacy, &target);

        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
