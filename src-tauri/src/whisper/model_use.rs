//! Process-wide leases for local Whisper model files.
//!
//! Deletion has to behave the same on every OS: Unix can unlink a file a child
//! still has open, while Windows refuses. A lease makes deletion fail fast on
//! both platforms while a download or transcription is using the weights.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::models_dir;

fn active_models() -> &'static Mutex<HashMap<String, usize>> {
    static ACTIVE: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn active_models_guard() -> MutexGuard<'static, HashMap<String, usize>> {
    // A panic while holding this lock cannot corrupt the map's invariants:
    // every mutation is a single insert/remove, so recover the data.
    active_models()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps a model counted as in use until dropped.
pub(crate) struct ModelLease {
    file: String,
}

impl Drop for ModelLease {
    fn drop(&mut self) {
        let mut active = active_models_guard();
        if let Some(count) = active.get_mut(&self.file) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                active.remove(&self.file);
            }
        }
    }
}

/// Registers a model as in use. Multiple readers are allowed.
pub(crate) fn lease_model(file: &str) -> ModelLease {
    *active_models_guard().entry(file.to_string()).or_insert(0) += 1;
    ModelLease {
        file: file.to_string(),
    }
}

/// Deletes the writable copy of `file`, refusing while it is leased.
pub(crate) fn delete_model_file(file: &str) -> Result<(), String> {
    delete_model_at(&models_dir(), file)
}

fn delete_model_at(writable_dir: &Path, file: &str) -> Result<(), String> {
    // Hold the lock across the unlink so a new lease cannot start midway.
    let active = active_models_guard();
    if active.get(file).copied().unwrap_or(0) > 0 {
        return Err("That model is in use. Wait for the current transcription to finish.".into());
    }

    let path = writable_dir.join(file);
    if !path.is_file() {
        return Err("That model is not downloaded.".into());
    }

    // Best-effort cleanup of an interrupted download for the same model.
    let _ = std::fs::remove_file(path.with_extension("bin.tmp"));
    std::fs::remove_file(&path).map_err(|error| format!("Could not delete the model: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_model_dir(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("diarvox-model-use-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn unique_file(test: &str) -> String {
        format!("ggml-{}-{test}.bin", std::process::id())
    }

    #[test]
    fn delete_model_at_should_remove_the_downloaded_file() {
        let dir = temp_model_dir("delete");
        let file = unique_file("delete");
        let path = dir.join(&file);
        std::fs::write(&path, b"weights").expect("write model");

        delete_model_at(&dir, &file).expect("delete succeeds");

        assert!(!path.exists(), "the downloaded copy must be gone");
        std::fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    fn delete_model_at_should_remove_the_interrupted_download_temp_file() {
        let dir = temp_model_dir("delete-temp");
        let file = unique_file("delete-temp");
        std::fs::write(dir.join(&file), b"weights").expect("write model");
        let temp = dir.join(&file).with_extension("bin.tmp");
        std::fs::write(&temp, b"partial").expect("write temp");

        delete_model_at(&dir, &file).expect("delete succeeds");

        assert!(!temp.exists(), "the partial download must be gone");
        std::fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    fn delete_model_at_should_reject_a_missing_file() {
        let dir = temp_model_dir("missing");
        let file = unique_file("missing");

        let error = delete_model_at(&dir, &file).expect_err("missing file must fail");

        assert!(error.contains("not downloaded"), "got: {error}");
        std::fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    fn delete_model_at_should_reject_a_leased_model() {
        let dir = temp_model_dir("leased");
        let file = unique_file("leased");
        let path = dir.join(&file);
        std::fs::write(&path, b"weights").expect("write model");
        let _lease = lease_model(&file);

        let error = delete_model_at(&dir, &file).expect_err("leased model must fail");

        assert!(error.contains("in use"), "got: {error}");
        assert!(path.exists(), "a leased model must not be removed");
        std::fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    fn lease_model_should_hold_until_every_lease_is_dropped() {
        let dir = temp_model_dir("nested-lease");
        let file = unique_file("nested-lease");
        let path = dir.join(&file);
        std::fs::write(&path, b"weights").expect("write model");
        let first = lease_model(&file);
        let second = lease_model(&file);

        drop(first);
        let error = delete_model_at(&dir, &file).expect_err("second lease must still block");
        assert!(error.contains("in use"), "got: {error}");

        drop(second);
        delete_model_at(&dir, &file).expect("deletion succeeds after the last lease");
        std::fs::remove_dir_all(&dir).expect("remove temp dir");
    }
}
