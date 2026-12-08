//! Which models exist, where their files live, and which may be downloaded.
//!
//! The allow-list is the supply-chain boundary for model downloads: only these
//! filenames may ever be fetched. `WhisperModelInfo` joins that catalogue to
//! the on-disk state, including whether this machine can run the model.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::calibration::model_cost_units;
use super::capability::{
    available_memory_bytes, capability_hint, model_capability, ModelCapability,
};
use super::model_spec::model_requirements;
use super::WHISPER_MODEL_PATH;

/// Allow-listed whisper model files — only these may be downloaded (SEC-001).
pub(crate) const ALLOWED_MODELS: &[&str] = &[
    "ggml-tiny.bin",
    "ggml-tiny.en.bin",
    "ggml-base.bin",
    "ggml-base.en.bin",
    "ggml-small.bin",
    "ggml-small.en.bin",
    "ggml-medium.bin",
    "ggml-medium.en.bin",
    "ggml-distil-small.en.bin",
    "ggml-distil-medium.en.bin",
    "ggml-large-v3.bin",
    "ggml-large-v3-turbo.bin",
];

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WhisperModelInfo {
    pub file: String,
    pub label: String,
    pub params: String,
    pub size_mb: u64,
    pub hint: String,
    /// True when the model is readable from either a download or a bundle.
    pub is_downloaded: bool,
    /// True when an installed resource copy exists (read-only in packages).
    pub is_bundled: bool,
    /// True when a writable downloaded copy exists and may be deleted.
    pub can_delete: bool,
    /// Relative inference cost, `tiny = 1.0`. Drives the timeout budget.
    pub cost_units: f32,
    /// Peak memory in MB. `None` when the file is absent.
    pub required_memory_mb: Option<u64>,
    /// `true` once `required_memory_mb` came from a parsed ggml header rather
    /// than an estimate, so the UI can be explicit about confidence.
    pub requirements_are_measured: bool,
    /// Whether this model can run here right now, given free memory.
    pub capability: ModelCapability,
    /// Plain-language reason when `capability` is not `Ok`, else `None`.
    pub capability_hint: Option<String>,
    /// Free physical memory in MB, for showing alongside the requirement.
    pub available_memory_mb: u64,
}

type ModelCatalogEntry = (&'static str, &'static str, &'static str, u64, &'static str);

const MODELS: &[ModelCatalogEntry] = &[
    (
        "ggml-tiny.bin",
        "tiny",
        "39M",
        75,
        "fastest, lowest accuracy",
    ),
    (
        "ggml-tiny.en.bin",
        "tiny.en",
        "39M",
        75,
        "tiny English-only",
    ),
    ("ggml-base.bin", "base", "74M", 147, "balanced multilingual"),
    (
        "ggml-base.en.bin",
        "base.en",
        "74M",
        142,
        "balanced English-only",
    ),
    (
        "ggml-small.bin",
        "small",
        "244M",
        488,
        "better accuracy, ~3× base",
    ),
    (
        "ggml-small.en.bin",
        "small.en",
        "244M",
        466,
        "small English-only",
    ),
    (
        "ggml-medium.bin",
        "medium",
        "769M",
        1530,
        "high accuracy, ~3× small",
    ),
    (
        "ggml-medium.en.bin",
        "medium.en",
        "769M",
        1530,
        "medium English-only",
    ),
    (
        "ggml-distil-small.en.bin",
        "distil-small.en",
        "244M",
        300,
        "small accuracy at base speed",
    ),
    (
        "ggml-distil-medium.en.bin",
        "distil-medium.en",
        "385M",
        758,
        "medium accuracy at small speed",
    ),
    (
        "ggml-large-v3.bin",
        "large-v3",
        "1550M",
        2900,
        "best multilingual, slow",
    ),
    (
        "ggml-large-v3-turbo.bin",
        "large-v3-turbo",
        "809M",
        1600,
        "large accuracy at medium speed",
    ),
];

/// Builds one catalog row against the current free memory and model directories.
fn model_info_from_entry(
    entry: &ModelCatalogEntry,
    available: u64,
    writable_dir: &Path,
    bundled_dir: Option<&Path>,
) -> WhisperModelInfo {
    let (file, label, params, size_mb, hint) = *entry;
    let available_mb = available / (1024 * 1024);
    let writable = writable_dir.join(file);
    let bundled = bundled_dir.map(|dir| dir.join(file));
    let path = resolve_model_path(writable_dir, bundled_dir, file);
    let requirements = model_requirements(&path);
    let required_mb = requirements.peak_bytes.map(|b| b / (1024 * 1024));
    let capability = model_capability(file, available);
    WhisperModelInfo {
        file: file.to_string(),
        label: label.to_string(),
        params: params.to_string(),
        size_mb,
        hint: hint.to_string(),
        is_downloaded: path.exists(),
        is_bundled: bundled.as_deref().is_some_and(Path::is_file),
        can_delete: writable.is_file(),
        cost_units: model_cost_units(file),
        required_memory_mb: required_mb,
        requirements_are_measured: requirements.is_recognised(),
        capability,
        capability_hint: capability_hint(capability, required_mb, available_mb, "auto"),
        available_memory_mb: available_mb,
    }
}

/// Returns the allow-listed models with download status and capability.
pub(crate) fn list_available_models() -> Vec<WhisperModelInfo> {
    let available = available_memory_bytes();
    let writable_dir = models_dir();
    let bundled_dir = resource_candidate("models");
    MODELS
        .iter()
        .map(|entry| model_info_from_entry(entry, available, &writable_dir, bundled_dir.as_deref()))
        .collect()
}

/// Returns the catalog row for one allow-listed model, or `None` for an unknown id.
pub(crate) fn model_info_for(file: &str) -> Option<WhisperModelInfo> {
    let entry = MODELS.iter().find(|entry| entry.0 == file)?;
    let bundled_dir = resource_candidate("models");
    Some(model_info_from_entry(
        entry,
        available_memory_bytes(),
        &models_dir(),
        bundled_dir.as_deref(),
    ))
}

pub(crate) fn is_allowed_model(file: &str) -> bool {
    ALLOWED_MODELS.contains(&file)
}

/// The writable directory model weights live in.
///
/// Anchored to the executable, never to the process CWD: `tauri dev` runs the
/// app with `src-tauri/` as its working directory, so a CWD-relative
/// destination quietly created a second `models/` folder inside the crate.
///
/// Order: the checkout root found by walking up to `src-tauri/tauri.conf.json`,
/// `models/` beside the exe (portable folder), the per-user data dir, then the
/// exe-adjacent path as a last resort.
///
/// The checkout root has to precede the data dir so development uses the
/// repo's own weights. Installed resources are deliberately excluded here:
/// they are read-only in AppImage and root-owned under `/usr/lib/Diarvox` in
/// the `.deb`, so downloads must never target them. Bundled weights remain
/// readable through [`find_whisper_model_path_for_file`].
pub(crate) fn models_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    models_dir_from(exe_dir.as_deref(), crate::platform::data_dir().ok())
}

/// Picks the writable model directory without touching the filesystem beyond
/// probing for a portable `models/` folder. Split from [`models_dir`] so the
/// installed layout can be tested without moving the test binary.
fn models_dir_from(exe_dir: Option<&Path>, data_dir: Option<PathBuf>) -> PathBuf {
    if let Some(root) = exe_dir.and_then(checkout_root) {
        return root.join("models");
    }
    if let Some(adjacent) = exe_dir.map(|dir| dir.join("models")) {
        if adjacent.is_dir() {
            return adjacent;
        }
    }
    if let Some(data) = data_dir {
        return data.join("models");
    }
    exe_dir.map_or_else(|| PathBuf::from("models"), |dir| dir.join("models"))
}

/// `src-tauri/`'s parent, identified by the Tauri config only a checkout has.
fn checkout_root(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir
        .ancestors()
        .find(|dir| dir.join("tauri.conf.json").is_file())
        .and_then(Path::parent)
        .map(Path::to_path_buf)
}

/// Resolves `file` for reading: the downloaded copy first, then the bundled
/// resource. Returns the writable target when neither exists, so callers can
/// report where a download would land.
pub(crate) fn find_whisper_model_path_for_file(file: &str) -> PathBuf {
    let bundled_dir = resource_candidate("models");
    resolve_model_path(&models_dir(), bundled_dir.as_deref(), file)
}

/// Picks the readable copy of `file`: downloaded first, then bundled. When
/// neither exists, returns the writable target for a future download.
fn resolve_model_path(writable_dir: &Path, bundled_dir: Option<&Path>, file: &str) -> PathBuf {
    let downloaded = writable_dir.join(file);
    if downloaded.exists() {
        return downloaded;
    }
    if let Some(bundled) = bundled_dir.map(|dir| dir.join(file)) {
        if bundled.exists() {
            return bundled;
        }
    }
    downloaded
}

/// Resolves the compile-time default model inside [`models_dir`].
#[allow(dead_code)]
pub(crate) fn find_whisper_model_path() -> std::path::PathBuf {
    find_whisper_model_path_for_file(WHISPER_MODEL_PATH)
}

/// Installed resource directory, recorded once from setup via
/// [`set_resource_dir`].
static RESOURCE_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();

/// Records the installed resource dir for sidecar resolution. Called once
/// from setup; later calls are ignored. Never fails.
pub(crate) fn set_resource_dir(dir: std::path::PathBuf) {
    let _ = RESOURCE_DIR.set(dir);
}

/// Probes `rel` inside the installed resource dir. Tauri maps a
/// `../vendor/x` resource entry to `_up_/vendor/x`, so both the flat and
/// the `_up_`-prefixed layouts are tried. Returns None in dev (no files).
pub(crate) fn resource_candidate(rel: &str) -> Option<PathBuf> {
    let dir = RESOURCE_DIR.get()?;
    [dir.join(rel), dir.join("_up_").join(rel)]
        .into_iter()
        .find(|p| p.exists())
}

/// Resolves the CPU/default `whisper-cli`: installed resource dir, then next
/// to the app executable, then the repo's vendored copy. Returns a path even
/// if it doesn't exist — the caller decides how to report it.
pub(crate) fn find_whisper_cli_path() -> PathBuf {
    find_whisper_cli("whisper-cli")
}

/// Resolves the Vulkan-enabled CLI used by the GPU path. Linux ships a separate
/// binary so a missing `libvulkan.so.1` cannot break CPU-only machines; other
/// platforms use the one binary that carries both backends.
pub(crate) fn find_whisper_gpu_cli_path() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        find_whisper_cli("whisper-cli-vulkan")
    }
    #[cfg(not(target_os = "linux"))]
    {
        find_whisper_cli("whisper-cli")
    }
}

fn find_whisper_cli(base: &str) -> PathBuf {
    let name = crate::platform::executable_name(base);
    #[cfg(target_os = "linux")]
    if let Some(path) = find_linux_whisper_cli(&name) {
        return path;
    }
    if let Some(p) = resource_candidate(&format!("vendor/whisper/{name}")) {
        return p;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(&name);
            if p.exists() {
                return p;
            }
            // When exe is in `target/release` (or `target/release/deps` for tests),
            // walk up to the repo root and check the vendored copy.
            for ancestor in dir.ancestors() {
                let candidate = ancestor.join("vendor/whisper").join(&name);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from(name)
}

/// Linux sidecars live in `vendor/whisper-linux/`: installed resource first,
/// then next to the app executable (dev staging), then the repo checkout.
#[cfg(target_os = "linux")]
fn find_linux_whisper_cli(name: &str) -> Option<PathBuf> {
    const LINUX_WHISPER_DIR: &str = "vendor/whisper-linux";
    if let Some(path) = resource_candidate(&format!("{LINUX_WHISPER_DIR}/{name}")) {
        return Some(path);
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let adjacent = dir.join(name);
    if adjacent.exists() {
        return Some(adjacent);
    }
    dir.ancestors()
        .map(|ancestor| ancestor.join(LINUX_WHISPER_DIR).join(name))
        .find(|candidate| candidate.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_allowed_model_should_allow_listed_and_reject_other() {
        assert!(is_allowed_model("ggml-base.en.bin"));
        assert!(is_allowed_model("ggml-large-v3-turbo.bin"));
        assert!(!is_allowed_model("../etc/passwd"));
        assert!(!is_allowed_model("ggml-base.en.bin; rm -rf /"));
    }

    #[test]
    fn list_available_models_should_return_the_full_catalog() {
        let models = list_available_models();
        assert_eq!(models.len(), 12);
        assert!(
            models.iter().any(|m| m.file == "ggml-base.en.bin"),
            "base.en must be in the catalog"
        );
    }

    #[test]
    fn model_info_for_should_return_the_selected_catalog_row() {
        let info = model_info_for("ggml-base.en.bin").expect("base.en in catalog");
        assert_eq!(info.file, "ggml-base.en.bin");
        assert_eq!(info.label, "base.en");
    }

    #[test]
    fn model_info_for_should_return_none_for_an_unknown_file() {
        assert!(model_info_for("not-a-model.bin").is_none());
    }

    fn temp_model_dir(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("diarvox-model-path-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn model_info_from_entry_should_mark_downloaded_copy_as_deletable() {
        let root = temp_model_dir("info-downloaded");
        let writable = root.join("writable");
        std::fs::create_dir_all(&writable).expect("create writable dir");
        std::fs::write(writable.join("ggml-tiny.bin"), b"weights").expect("write model");

        let info = model_info_from_entry(&MODELS[0], 4 * 1024 * 1024 * 1024, &writable, None);

        assert!(info.is_downloaded);
        assert!(!info.is_bundled);
        assert!(info.can_delete);
        std::fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    fn model_info_from_entry_should_mark_bundled_only_copy_as_read_only() {
        let root = temp_model_dir("info-bundled-only");
        let writable = root.join("writable");
        let bundled = root.join("bundled");
        std::fs::create_dir_all(&bundled).expect("create bundled dir");
        std::fs::write(bundled.join("ggml-tiny.bin"), b"weights").expect("write bundled");

        let info = model_info_from_entry(
            &MODELS[0],
            4 * 1024 * 1024 * 1024,
            &writable,
            Some(&bundled),
        );

        assert!(info.is_downloaded);
        assert!(info.is_bundled);
        assert!(!info.can_delete);
        std::fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    fn model_info_from_entry_should_report_both_flags_when_both_copies_exist() {
        let root = temp_model_dir("info-both");
        let writable = root.join("writable");
        let bundled = root.join("bundled");
        std::fs::create_dir_all(&writable).expect("create writable dir");
        std::fs::create_dir_all(&bundled).expect("create bundled dir");
        std::fs::write(writable.join("ggml-tiny.bin"), b"weights").expect("write downloaded");
        std::fs::write(bundled.join("ggml-tiny.bin"), b"weights").expect("write bundled");

        let info = model_info_from_entry(
            &MODELS[0],
            4 * 1024 * 1024 * 1024,
            &writable,
            Some(&bundled),
        );

        assert!(info.is_downloaded);
        assert!(info.is_bundled);
        assert!(info.can_delete);
        std::fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    fn resolve_model_path_should_prefer_the_downloaded_copy() {
        let root = temp_model_dir("prefer-downloaded");
        let writable = root.join("writable");
        let bundled = root.join("bundled");
        std::fs::create_dir_all(&writable).expect("create writable dir");
        std::fs::create_dir_all(&bundled).expect("create bundled dir");
        std::fs::write(writable.join("ggml-tiny.bin"), b"downloaded").expect("write downloaded");
        std::fs::write(bundled.join("ggml-tiny.bin"), b"bundled").expect("write bundled");

        let path = resolve_model_path(&writable, Some(&bundled), "ggml-tiny.bin");

        assert_eq!(path, writable.join("ggml-tiny.bin"));
        std::fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    fn resolve_model_path_should_fall_back_to_the_bundled_copy() {
        let root = temp_model_dir("fall-back-bundled");
        let writable = root.join("writable");
        let bundled = root.join("bundled");
        std::fs::create_dir_all(&bundled).expect("create bundled dir");
        std::fs::write(bundled.join("ggml-base.bin"), b"bundled").expect("write bundled");

        let path = resolve_model_path(&writable, Some(&bundled), "ggml-base.bin");

        assert_eq!(path, bundled.join("ggml-base.bin"));
        std::fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    fn resolve_model_path_should_return_the_writable_target_when_absent() {
        let root = temp_model_dir("absent");
        let writable = root.join("writable");
        let bundled = root.join("bundled");

        let path = resolve_model_path(&writable, Some(&bundled), "ggml-tiny.bin");

        assert_eq!(path, writable.join("ggml-tiny.bin"));
        std::fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    fn models_dir_should_resolve_beside_the_crate_not_inside_it() {
        // Regression: `tauri dev` runs with CWD `src-tauri/`, so a relative
        // destination created a second `models/` folder inside the crate. Dev
        // also mirrors bundled resources into `target/<profile>/_up_/models`,
        // which must not shadow the checkout either.
        let dir = models_dir();
        assert_eq!(dir.file_name().and_then(|n| n.to_str()), Some("models"));
        let parent = dir.parent().expect("models dir has a parent");
        assert!(
            parent.join("src-tauri").is_dir(),
            "weights must live beside src-tauri/, got {}",
            dir.display()
        );
    }

    #[test]
    fn models_dir_should_use_per_user_data_when_outside_a_checkout() {
        let root = temp_model_dir("installed-layout");
        let exe_dir = root.join("usr").join("bin");
        std::fs::create_dir_all(&exe_dir).expect("create fake bin dir");
        let data_dir = root.join("data");

        let dir = models_dir_from(Some(&exe_dir), Some(data_dir.clone()));

        assert_eq!(dir, data_dir.join("models"));
        std::fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    fn find_whisper_model_path_for_file_should_target_models_dir_when_absent() {
        let file = "ggml-distil-small.en.bin";
        assert_eq!(
            find_whisper_model_path_for_file(file).parent(),
            Some(models_dir().as_path()),
            "a not-yet-downloaded model must land in the one models/ dir"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn find_whisper_cli_path_should_use_the_pinned_linux_cpu_binary() {
        let path = find_whisper_cli_path();

        assert!(
            path.ends_with("vendor/whisper-linux/whisper-cli"),
            "expected the pinned Linux CPU sidecar, got {}",
            path.display()
        );
        assert!(path.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn find_whisper_gpu_cli_path_should_use_the_pinned_linux_vulkan_binary() {
        let path = find_whisper_gpu_cli_path();

        assert!(
            path.ends_with("vendor/whisper-linux/whisper-cli-vulkan"),
            "expected the pinned Linux Vulkan sidecar, got {}",
            path.display()
        );
        assert!(path.exists());
    }
}
