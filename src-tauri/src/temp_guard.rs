//! Small shared helpers for scoped filesystem cleanup.

use std::path::PathBuf;

/// Deletes `path` when the returned guard drops, so temp files never outlive
/// the current scope — including on early returns and error paths.
///
/// ```text
/// let _guard = remove_on_drop(temp_path.clone()); // temp_path still usable
/// ```
pub(crate) fn remove_on_drop(path: PathBuf) -> impl Drop {
    scopeguard::guard(path, |p| {
        let _ = std::fs::remove_file(&p);
    })
}
