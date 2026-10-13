//! Which models exist, where their files live, and which may be downloaded.
//!
//! The allow-list is the supply-chain boundary for model downloads: only these
//! filenames may ever be fetched. `WhisperModelInfo` joins that catalogue to
//! the on-disk state, including whether this machine can run the model.

use std::path::PathBuf;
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
    pub is_downloaded: bool,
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

/// Returns the allow-listed models with download status and capability.
pub(crate) fn list_available_models() -> Vec<WhisperModelInfo> {
    const MODELS: &[(&str, &str, &str, u64, &str)] = &[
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
    let available = available_memory_bytes();
    let available_mb = available / (1024 * 1024);
    MODELS
        .iter()
        .map(|(file, label, params, size_mb, hint)| {
            let requirements = model_requirements(&find_whisper_model_path_for_file(file));
            let required_mb = requirements.peak_bytes.map(|b| b / (1024 * 1024));
            let capability = model_capability(file, available);
            WhisperModelInfo {
                file: file.to_string(),
                label: label.to_string(),
                params: params.to_string(),
                size_mb: *size_mb,
                hint: hint.to_string(),
                is_downloaded: find_whisper_model_path_for_file(file).exists(),
                cost_units: model_cost_units(file),
                required_memory_mb: required_mb,
                requirements_are_measured: requirements.is_recognised(),
                capability,
                capability_hint: capability_hint(capability, required_mb, available_mb, "auto"),
                available_memory_mb: available_mb,
            }
        })
        .collect()
}

pub(crate) fn is_allowed_model(file: &str) -> bool {
    ALLOWED_MODELS.contains(&file)
}

fn keyring_entry(provider: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("com.localdictation.whisper", provider).map_err(|e| e.to_string())
}

pub(crate) fn get_api_key(provider: &str) -> Option<String> {
    keyring_entry(provider).ok()?.get_password().ok()
}

pub(crate) fn set_api_key(provider: &str, key: &str) -> Result<(), String> {
    let entry = keyring_entry(provider)?;
    if key.is_empty() {
        // Empty key = delete (UI "Delete" button uses this path)
        let _ = entry.delete_password();
        Ok(())
    } else {
        entry.set_password(key).map_err(|e| e.to_string())
    }
}

/// Finds the given `file` under `models/` next to the exe or walking up to repo root.
pub(crate) fn find_whisper_model_path_for_file(file: &str) -> std::path::PathBuf {
    let rel = format!("models/{file}");
    if let Some(p) = resource_candidate(&rel) {
        return p;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(&rel);
            if p.exists() {
                return p;
            }
            for ancestor in dir.ancestors() {
                let candidate = ancestor.join(&rel);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
    }
    std::path::PathBuf::from(rel)
}

/// Finds `ggml-base.bin` next to the exe (for `target/release/OffRecord.exe` double-click),
/// or in the project root (repo layout), or at `WHISPER_MODEL_PATH` from cwd.
#[allow(dead_code)]
pub(crate) fn find_whisper_model_path() -> std::path::PathBuf {
    find_whisper_model_path_for_file(WHISPER_MODEL_PATH)
}

/// Resolves `whisper-cli.exe` at runtime. Order: installed resource dir
/// (set once from setup via [`set_resource_dir`]), alongside `OffRecord.exe`
/// (placed there by `bundle-whisper-cli.ps1`); dev fallback walks up from
/// the exe to find the repo's vendored `vendor/whisper/` copy.
/// Returns a path even if it doesn't exist — caller decides how to report.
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

pub(crate) fn find_whisper_cli_path() -> PathBuf {
    if let Some(p) = resource_candidate("vendor/whisper/whisper-cli.exe") {
        return p;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("whisper-cli.exe");
            if p.exists() {
                return p;
            }
            // When exe is in `target/release` (or `target/release/deps` for tests),
            // walk up to the repo root and check the vendored copy.
            for ancestor in dir.ancestors() {
                let candidate = ancestor.join("vendor/whisper/whisper-cli.exe");
                if candidate.exists() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from("whisper-cli.exe")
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
    fn list_available_models_should_return_12_with_download_status() {
        let models = list_available_models();
        assert_eq!(models.len(), 12);
        let base_en = models
            .iter()
            .find(|m| m.file == "ggml-base.en.bin")
            .expect("base.en in list");
        assert!(
            base_en.is_downloaded,
            "base.en should be downloaded in this repo"
        );
    }
}
