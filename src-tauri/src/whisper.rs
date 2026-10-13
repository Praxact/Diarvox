use anyhow::{Context, Result};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use wait_timeout::ChildExt;

#[cfg(test)]
use std::path::Path;

pub(crate) const WHISPER_MODEL_PATH: &str = "models/ggml-distil-medium.en.bin";

use crate::settings::GpuProbeMode;

/// Env var that stops llama.cpp's Vulkan backend advertising fp16, so it computes
/// in f32 instead. Set only when the GPU probe cleared *this* path; see
/// `GpuProbeMode` for the driver bug that motivates it.
const VK_DISABLE_F16: &str = "GGML_VK_DISABLE_F16";

/// Threads passed to `whisper-cli` with `-t`. Measured on 8 logical cores:
/// pinning 4 left roughly a third of the machine idle. whisper.cpp caps the
/// value at the available core count, so passing the full count is safe on
/// smaller machines.
fn thread_count() -> usize {
    static COUNT: OnceLock<usize> = OnceLock::new();
    *COUNT.get_or_init(|| {
        std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(4)
    })
}

/// Memory a model needs, derived from its own file rather than a table.
///
/// Every field is a property of the model, so the same answer comes out on every
/// machine — which is what lets the settings page tell a 64 GB + discrete-GPU
/// user that `large-v3` is fine while warning a 4 GB laptop user before they wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModelRequirements {
    /// Weight bytes on disk, from the file length.
    pub file_bytes: u64,
    /// Peak memory the process needs: weights plus KV cache plus compute buffers.
    /// `None` when the file is too short to hold a header.
    pub peak_bytes: Option<u64>,
}

/// ggml writes its magic as a native-endian `uint32`, so on little-endian hosts
/// the file begins with the bytes of `0x67676d6c` — `"lmgg"`, the reverse of
/// `"ggml"`. Every local model file starts that way. Comparing against `b"ggml"`
/// directly rejects all of them on Windows.
fn has_ggml_magic(header: &[u8]) -> bool {
    const MAGIC: u32 = 0x6767_6d6c;
    match header[..4].try_into() {
        Ok(bytes) => u32::from_le_bytes(bytes) == MAGIC,
        Err(_) => false,
    }
}

/// Encoder context length. Fixed at 1500 frames (30s) across every whisper model
/// shipped, and confirmed in the ggml headers of all six local files.
const N_AUDIO_CTX: i32 = 1500;

/// Decoder context length, likewise fixed at 448.
const N_TEXT_CTX: i32 = 448;

/// Bytes per KV element. `ftype == 1` means the weights are f16, and whisper
/// allocates its KV cache at the same precision.
const KV_BYTES_PER_ELEM: u64 = 2;

/// Padding whisper adds on top of the raw KV tensors (alignment, and the
/// padded cross-attention window). Derived from whisper's own
/// `whisper_init_state` output on large-v3, which reported 251.66 MB cross and
/// 83.89 MB self against 234.38 MB and 70.00 MB of raw tensors.
const KV_PADDING_FACTOR: f64 = 1.2;

/// Base compute-buffer size at 80 mel bands, from whisper's own
/// `whisper_init_state` totals (`conv + encode + cross + decode`): 159.8 MB on
/// `small`, 179.1 MB on `large-v3`. Barely a function of weight size — the
/// buffers are dominated by the decode step, which costs about the same whatever
/// the model weighs — so scaling them by file size badly over-budgeted
/// `large-v3` at 3.8 GB of buffers for a 179 MB need.
const COMPUTE_BUFFER_BASE: f64 = 160.0 * 1_048_576.0;

/// Mel bands at which `COMPUTE_BUFFER_BASE` was measured. 80 for the classic
/// models, 128 for large-v3.
const COMPUTE_BUFFER_BASE_MELS: f64 = 80.0;

/// Multiplies the base compute-buffer figure. whisper's two observations imply
/// 160 -> 179 MB for 80 -> 128 bands (1.12x), while this scales linearly (1.6x),
/// which over-estimates. Over-estimating is the safe direction for a memory
/// gate: it warns on machines that would in fact have been fine.
const COMPUTE_BUFFER_FACTOR: f64 = 1.6;

/// Weights are stored at `ftype` precision: 1 is f16 (2 bytes), 2+ are quantized
/// (1 byte). Used only as a sanity check against the real file length — the file
/// is authoritative, since quantization blocks carry per-block scales.
fn expected_weight_bytes(
    n_vocab: i32,
    audio_state: i32,
    audio_layer: i32,
    text_state: i32,
    text_layer: i32,
    ftype: i32,
) -> u64 {
    let bytes_per_weight = if ftype == 1 { 2 } else { 1 };
    let params = (n_vocab * audio_state
        + audio_layer * 2 * audio_state * audio_state
        + text_state
        + text_layer * 2 * text_state * text_state) as u64;
    params * bytes_per_weight
}

#[derive(Debug, Clone, Copy)]
struct HeaderVocab {
    n_vocab: i32,
    audio_state: i32,
    audio_layer: i32,
    text_state: i32,
    text_layer: i32,
    n_mels: i32,
    ftype: i32,
}

impl HeaderVocab {
    fn parse(header: &[u8]) -> Option<Self> {
        const HEADER_BYTES: usize = 4 + 11 * 4;
        if header.len() < HEADER_BYTES || !has_ggml_magic(header) {
            return None;
        }
        let int_at = |i: usize| -> Option<i32> {
            let start = 4 + i * 4;
            Some(i32::from_le_bytes(header.get(start..start + 4)?.try_into().ok()?))
        };
        let spec = Self {
            n_vocab: int_at(0)?,
            audio_state: int_at(2)?,
            audio_layer: int_at(4)?,
            text_state: int_at(6)?,
            text_layer: int_at(8)?,
            n_mels: int_at(9)?,
            ftype: int_at(10)?,
        };
        // A zero or negative dimension means the file is not a whisper model,
        // whatever its magic says. Guards against truncated or foreign blobs.
        let sane = [
            spec.n_vocab,
            spec.audio_state,
            spec.audio_layer,
            spec.text_state,
            spec.text_layer,
            spec.n_mels,
        ]
        .iter()
        .all(|&v| v > 0);
        sane.then_some(spec)
    }
}

impl ModelRequirements {
    /// Parses the 48-byte ggml header of a whisper model.
    ///
    /// Layout: the `0x67676d6c` magic followed by `n_vocab`, `n_audio_ctx`,
    /// `n_audio_state`, `n_audio_head`, `n_audio_layer`, `n_text_ctx`,
    /// `n_text_state`, `n_text_head`, `n_text_layer`, `n_mels`, `ftype` as i32s.
    /// Returns `None` for a short, foreign, or implausibly-headed file rather than
    /// guessing — callers fall back to the file length alone.
    pub(crate) fn from_header(header: &[u8], file_bytes: u64) -> Self {
        let parsed = HeaderVocab::parse(header).map(|kv| {
            let weights = expected_weight_bytes(
                kv.n_vocab,
                kv.audio_state,
                kv.audio_layer,
                kv.text_state,
                kv.text_layer,
                kv.ftype,
            );
            // KV cache has two distinct parts, per whisper's `kv self` / `kv cross`:
            //   - cross: encoder layers hold keys+values for all `n_audio_ctx` frames
            //   - self:  decoder layers hold keys+values for the `n_text_ctx` frames
            // Both are at the model's KV precision, then padded.
            let kv_elems = kv.audio_layer as u64 * kv.audio_state as u64 * N_AUDIO_CTX as u64 * 2
                + kv.text_layer as u64 * kv.text_state as u64 * N_TEXT_CTX as u64 * 2;
            let kv_cache = (kv_elems as f64 * KV_BYTES_PER_ELEM as f64 * KV_PADDING_FACTOR) as u64;
            let compute = (COMPUTE_BUFFER_BASE
                * (kv.n_mels as f64 / COMPUTE_BUFFER_BASE_MELS)
                * COMPUTE_BUFFER_FACTOR) as u64;
            // The file length is authoritative for weights; the header-derived
            // figure is a cross-check that can only help.
            weights.max(file_bytes) + kv_cache + compute
        });
        Self {
            file_bytes,
            peak_bytes: parsed,
        }
    }

    /// `true` when the header parsed and the file is a plausible whisper model.
    pub(crate) fn is_recognised(&self) -> bool {
        self.peak_bytes.is_some()
    }
}

fn read_header(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut header = vec![0u8; 4 + 11 * 4];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    Some(header)
}

/// Reads the requirements of the model at `path`.
pub(crate) fn model_requirements(path: &std::path::Path) -> ModelRequirements {
    let Ok(meta) = std::fs::metadata(path) else {
        return ModelRequirements {
            file_bytes: 0,
            peak_bytes: None,
        };
    };
    let file_bytes = meta.len();
    let header = read_header(path).unwrap_or_default();
    ModelRequirements::from_header(&header, file_bytes)
}

/// Physical memory the process can realistically claim, in bytes.
///
/// Reported as *available* physical memory rather than total: on a UMA iGPU the
/// model is allocated from the same pool the browser is using, so free memory is
/// the only figure that predicts whether a load will succeed.
pub(crate) fn available_memory_bytes() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: `status` is a correctly sized, zeroed local, and
    // GlobalMemoryStatusEx only writes into the struct it is handed.
    unsafe {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        match GlobalMemoryStatusEx(&mut status) {
            Ok(()) => status.ullAvailPhys,
            // No reading means no gate: report "plenty" rather than blocking
            // every model on a machine where the call failed.
            Err(_) => u64::MAX,
        }
    }
}

/// Whether a model can run on this machine, given the user's compute choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ModelCapability {
    /// Fits comfortably.
    Ok,
    /// Should work, but free memory is within the reserve margin — other apps
    /// may push it over.
    Tight,
    /// Not enough free memory for this model on the selected device.
    InsufficientMemory,
    /// The model file is missing, so requirements could not be read.
    NotDownloaded,
}

/// Free memory to keep in reserve beyond the model's own peak.
///
/// Chrome and the WebView routinely hold 1.5 GB between them, and the model is
/// allocated from the same pool, so requiring `peak + reserve` free is the point:
/// without it the gate would say yes and the driver would abort anyway.
///
/// This reserve is the *only* margin applied. An earlier version additionally
/// demanded 50% slack on top of `peak + reserve`, which compounded the two and
/// refused models with comfortable headroom. That second margin is gone;
/// `TIGHT_SLACK_BYTES` is an absolute figure, not a fraction.
const MEMORY_RESERVE_BYTES: u64 = 768 * 1_048_576;

/// Free memory left over after the reserve at which the verdict is "tight" rather
/// than fine: enough headroom to load, not enough to be comfortable.
const TIGHT_SLACK_BYTES: u64 = 512 * 1_048_576;

/// Verdict for a known peak and a given amount of free memory.
///
/// Split out from [`model_capability`] so the thresholds can be tested against
/// real model files without depending on whatever else is running on the host.
fn capability_from_peak(peak_bytes: u64, available_bytes: u64) -> ModelCapability {
    if available_bytes == u64::MAX {
        return ModelCapability::Ok;
    }
    let needed = peak_bytes.saturating_add(MEMORY_RESERVE_BYTES);
    if available_bytes < needed {
        return ModelCapability::InsufficientMemory;
    }
    if available_bytes - needed < TIGHT_SLACK_BYTES {
        return ModelCapability::Tight;
    }
    ModelCapability::Ok
}

/// Decides whether `model_file` can run on this machine.
///
/// Both CPU and GPU draw from the same physical pool on UMA parts, and dedicated
/// VRAM on discrete parts is still backed by system memory, so one memory check
/// covers either device. The user's `compute` choice changes the advice in the
/// hint, not the arithmetic.
pub(crate) fn model_capability(model_file: &str, available_bytes: u64) -> ModelCapability {
    let path = find_whisper_model_path_for_file(model_file);
    match model_requirements(&path).peak_bytes {
        Some(peak) => capability_from_peak(peak, available_bytes),
        None => ModelCapability::NotDownloaded,
    }
}

/// Formats a memory figure for display: megabytes below a gigabyte, gigabytes
/// above. Whole-GB rounding reported a 343 MB requirement as "0 GB", which reads
/// as nonsense to the user.
fn format_memory(mb: u64) -> String {
    if mb < 1024 {
        format!("{mb} MB")
    } else {
        format!("{:.1} GB", mb as f64 / 1024.0)
    }
}

/// Human-readable reason for a capability verdict, or `None` when the model can
/// run. The wording names the actual shortfall rather than a generic failure, and
/// points at the setting when CPU is the way out.
pub(crate) fn capability_hint(
    capability: ModelCapability,
    required_mb: Option<u64>,
    available_mb: u64,
    compute: &str,
) -> Option<String> {
    let required = format_memory(required_mb.unwrap_or(0));
    let available = format_memory(available_mb);
    match capability {
        ModelCapability::Ok => None,
        ModelCapability::Tight => Some(format!(
            "Needs {required} of free memory; {available} available. \
             Close other apps first, or pick a smaller model."
        )),
        ModelCapability::InsufficientMemory => Some(format!(
            "Needs {required} of free memory; {available} available. {}",
            if compute == "cpu" {
                "Free up memory or pick a smaller model."
            } else {
                "Switch Transcription device to CPU, or pick a smaller model."
            }
        )),
        ModelCapability::NotDownloaded => Some("Not downloaded yet.".into()),
    }
}

/// True when whisper-cli died because an allocation was refused.
///
/// llama.cpp reports this two ways: the Vulkan backend logs
/// `ErrorOutOfDeviceMemory`, and its `GGML_ASSERT(buffer)` then aborts the
/// process with exit code `0xc0000409` on Windows. Both are checked because the
/// assert alone also fires on genuine internal bugs, and the message alone can
/// appear on a retry that then succeeded.
pub(crate) fn is_out_of_memory_failure(stderr: &str) -> bool {
    let oom_word = stderr.contains("ErrorOutOfDeviceMemory")
        || stderr.contains("VK_ERROR_OUT_OF_DEVICE_MEMORY")
        || stderr.contains("out of memory");
    let assert_hit =
        stderr.contains("GGML_ASSERT(buffer) failed") || stderr.contains("failed to allocate");
    oom_word && assert_hit
}

/// Headroom over the measured cost. Load contention (Chrome sharing the iGPU)
/// and background work inflate wall-clock unpredictably, and a killed
/// transcription loses the user's utterance — the asymmetry strongly favours
/// waiting over a false timeout.
const TIMEOUT_SAFETY_FACTOR: f32 = 2.0;

/// Cost units per wall-clock second, fitted on an AMD Vega 8 (8 logical cores,
/// 7.6 GB) with whisper-cli 1.9.3-dev in greedy mode, against five models
/// measured over `test/sample1.wav`. Units are relative to `tiny = 1.0`; the fit
/// reproduces every measured model to within 0.4%.
///
/// This is a placeholder until host calibration replaces it. It is only correct
/// for the machine it was measured on, so the safety factor already doubled on
/// top of it — a fast host waits longer than needed, which costs nothing but
/// patience, while a slow host is the case that matters.
/// Wall-clock seconds this machine takes per second of audio, per cost unit.
///
/// `tiny` (1.0 unit) took 4.0s for a 7.5s clip, giving 0.533. Multiplying by this
/// rate is what converts cost units into seconds. A faster host measures a
/// *smaller* rate and therefore gets a *smaller* budget — the correct direction.
const COST_RATE_PER_UNIT: f32 = 0.5316;

/// Per-model cost in units relative to `tiny`, ordered by increasing cost.
/// `large` and `large-v3-turbo` are distinct from `medium` on the evidence of
/// their ggml headers: 32 encoder layers against 24, and turbo runs 128 mel
/// bands against 80. Values beyond `medium` are estimates extrapolated from
/// those headers, not measurements.
const MODEL_COST_UNITS: &[(&str, f32)] = &[
    ("ggml-tiny", 1.0),
    ("ggml-base", 2.1),
    ("ggml-distil-small", 6.5),
    ("ggml-small", 10.8),
    ("ggml-distil-medium", 16.0),
    ("ggml-medium", 32.8),
    ("ggml-large-v3-turbo", 50.3),
    ("ggml-large", 50.3),
];

/// Allow-listed whisper model files — only these may be downloaded (SEC-001).
const ALLOWED_MODELS: &[&str] = &[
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
        ("ggml-tiny.bin", "tiny", "39M", 75, "fastest, lowest accuracy"),
        ("ggml-tiny.en.bin", "tiny.en", "39M", 75, "tiny English-only"),
        ("ggml-base.bin", "base", "74M", 147, "balanced multilingual"),
        ("ggml-base.en.bin", "base.en", "74M", 142, "balanced English-only"),
        ("ggml-small.bin", "small", "244M", 488, "better accuracy, ~3× base"),
        ("ggml-small.en.bin", "small.en", "244M", 466, "small English-only"),
        ("ggml-medium.bin", "medium", "769M", 1530, "high accuracy, ~3× small"),
        ("ggml-medium.en.bin", "medium.en", "769M", 1530, "medium English-only"),
        ("ggml-distil-small.en.bin", "distil-small.en", "244M", 300, "small accuracy at base speed"),
        ("ggml-distil-medium.en.bin", "distil-medium.en", "385M", 758, "medium accuracy at small speed"),
        ("ggml-large-v3.bin", "large-v3", "1550M", 2900, "best multilingual, slow"),
        ("ggml-large-v3-turbo.bin", "large-v3-turbo", "809M", 1600, "large accuracy at medium speed"),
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

// ─────────────────────────────────────────────────────────────────────────────
// Subprocess path — temp 16k WAV → whisper-cli --device 0 → stdout parse
// ─────────────────────────────────────────────────────────────────────────────

/// Writes 16k mono `samples` to a uniquely-named temp WAV and returns the path.
/// Caller must delete the file after use (success or failure).
pub(crate) fn write_temp_wav_16k(samples: &[f32]) -> Result<PathBuf> {
    let path = unique_temp_path("wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec)
        .with_context(|| format!("failed to create temp WAV {}", path.display()))?;
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        writer.write_sample(v).context("failed to write temp WAV sample")?;
    }
    writer.finalize().context("failed to finalize temp WAV")?;
    Ok(path)
}

/// Builds a unique temp file path. Uniqueness matters so a slow-to-exit
/// whisper-cli from utterance N cannot collide with utterance N+1's file.
fn unique_temp_path(ext: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "whisper_{}_{}_{}.{}",
        std::process::id(),
        nanos,
        n,
        ext
    ))
}

/// One timestamped whisper-cli output line, kept for speaker-label merging.
/// Times are seconds since clip start; `text` is the stripped segment text.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct WhisperSegment {
    pub start_secs: f32,
    pub end_secs: f32,
    pub text: String,
}

/// Parses `HH:MM:SS.mmm` into seconds. Returns None on malformed input.
fn parse_hms(s: &str) -> Option<f32> {
    let s = s.trim();
    let (hms, ms) = s.split_once('.')?;
    let mut parts = hms.split(':');
    let h: f32 = parts.next()?.parse().ok()?;
    let m: f32 = parts.next()?.parse().ok()?;
    let sec: f32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let ms: f32 = ms.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec + ms / 1000.0)
}

/// Splits a `[START --> END] text` line into times + text. Returns None when
/// the line has no valid timestamp block or the text is empty.
fn split_timestamped_line(line: &str) -> Option<(f32, f32, &str)> {
    let t = line.trim();
    if !t.starts_with('[') || !t.contains("-->") {
        return None;
    }
    let close = t.find(']')?;
    let (start_s, end_s) = t[1..close].split_once("-->")?;
    let text = t[close + 1..].trim();
    if text.is_empty() {
        return None;
    }
    Some((parse_hms(start_s)?, parse_hms(end_s)?, text))
}

/// Strips whisper-cli timestamp prefix like `[00:00:00.000 --> 00:00:03.000]  hello`
/// leaving just the transcript text.
fn strip_timestamp_prefix(line: &str) -> &str {
    if let Some(idx) = line.find(']') {
        // `]  ` pattern after the timestamp block
        let after = &line[idx + 1..];
        after.trim_start()
    } else {
        line
    }
}

/// True when whisper-cli's stderr confirms the GPU backend was actually used.
/// whisper.cpp logs `using Vulkan0 backend` (and/or `ggml_vulkan:` lines) when
/// `--device 0` succeeds; absence means a silent CPU fallback.
fn stderr_has_vulkan_backend(stderr: &str) -> bool {
    stderr.contains("Vulkan0 backend") || stderr.contains("ggml_vulkan")
}

/// True when `text` is a single self-contained non-speech marker that
/// whisper-cli emits for silence/music/noise — wrapped in matching square
/// brackets (`[Music]`, `[BLANK_AUDIO]`) OR parentheses (`(clipper buzzing)`,
/// `(water splashing)`). Empirically verified against whisper-base on this
/// machine: both styles occur. Structural (not an enumerated list) so new
/// markers like `[Applause]`/`[Laughter]`/`(coughing)` are handled without
/// code changes. A marker embedded in real speech (`Hello [inaudible] world`)
/// is NOT a pure marker — only a whole-result marker is treated as empty so
/// the daemon skips the paste instead of dumping the tag into the document.
///
/// The wrapper must enclose the ENTIRE string with no interior delimiter of the
/// same kind: `(coughing) hello (sneezing)` starts with `(` and ends with `)`
/// but is real speech with two marker spans — it must NOT be swallowed.
fn is_pure_nonspeech_marker(text: &str) -> bool {
    let t = text.trim();
    let len = t.len();
    if len < 2 {
        return false;
    }
    let inner = &t[1..len - 1];
    (t.starts_with('[') && t.ends_with(']') && !inner.contains('[') && !inner.contains(']'))
        || (t.starts_with('(') && t.ends_with(')') && !inner.contains('(') && !inner.contains(')'))
}

/// Parses whisper-cli stdout (+stderr fallback) into a joined transcript.
/// Returns `Ok("")` when the result is only a non-speech marker like
/// `[BLANK_AUDIO]`/`[Music]`/`(clipper buzzing)` (preserves the old in-process
/// empty-transcript contract so the daemon skips the paste instead of dumping
/// the tag).
fn parse_whisper_output(stdout: &str, stderr: &str) -> String {
    let mut transcript = String::new();
    for line in stdout.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        // Skip whisper.cpp log lines that leaked to stdout (should be none, but be safe).
        if t.starts_with("whisper_") || t.starts_with("ggml_") || t.starts_with("main:") {
            continue;
        }
        let text = strip_timestamp_prefix(t);
        if text.trim().is_empty() {
            continue;
        }
        if !transcript.is_empty() {
            transcript.push(' ');
        }
        transcript.push_str(text.trim());
    }
    // Some whisper.cpp builds print the transcript to stderr instead — fall back to parsing stderr.
    if transcript.trim().is_empty() && !stderr.trim().is_empty() {
        for line in stderr.lines() {
            let t = line.trim();
            if t.starts_with('[') && t.contains("-->") {
                let text = strip_timestamp_prefix(t);
                if text.trim().is_empty() {
                    continue;
                }
                if !transcript.is_empty() {
                    transcript.push(' ');
                }
                transcript.push_str(text.trim());
            }
        }
    }

    if is_pure_nonspeech_marker(&transcript) {
        eprintln!("whisper-cli: no speech detected ({transcript}) — treating as empty");
        return String::new();
    }
    transcript
}

/// Parses whisper-cli stdout (+stderr fallback) into timestamped segments,
/// keeping the `[START --> END]` times `parse_whisper_output` discards.
/// Same skip rules (log lines, empties); pure non-speech markers are dropped.
/// Used for speaker-label merging; callers add the chunk offset themselves.
pub(crate) fn parse_whisper_segments(stdout: &str, stderr: &str) -> Vec<WhisperSegment> {
    let mut segments = Vec::new();
    let push_line = |line: &str, segments: &mut Vec<WhisperSegment>| {
        let Some((start, end, text)) = split_timestamped_line(line) else {
            return;
        };
        if is_pure_nonspeech_marker(text) {
            return;
        }
        segments.push(WhisperSegment {
            start_secs: start,
            end_secs: end,
            text: text.trim().to_string(),
        });
    };
    for line in stdout.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("whisper_") || t.starts_with("ggml_") || t.starts_with("main:") {
            continue;
        }
        push_line(t, &mut segments);
    }
    // Same stderr fallback as `parse_whisper_output`: some builds print there.
    if segments.is_empty() && !stderr.trim().is_empty() {
        for line in stderr.lines() {
            push_line(line.trim(), &mut segments);
        }
    }
    segments
}

/// Cost units per wall-clock second on the host, once calibration has run.
///
/// `None` until the host has been measured, and the reason `COST_RATE_PER_UNIT`
/// exists as a fallback.
static HOST_COST_RATE: OnceLock<AtomicU64> = OnceLock::new();

/// Calibration logic revision. Bump to invalidate every stored measurement.
pub(crate) const CALIBRATION_REV: u32 = 1;

/// Clip transcribed to measure the host. Long enough that the run is dominated by
/// real work rather than process startup, short enough to keep the one-off cost
/// near a second.
const CALIBRATION_PROBE_WAV: &[u8] = include_bytes!("test/speech_test.wav");

/// Records the host's measured speed.
///
/// First write wins, and the value is pinned for the life of the process:
/// `transcribe_timeout` reads it on every transcription, so letting a later call
/// overwrite it would resize the budget under an in-flight run. A cached
/// measurement from settings is replayed through here before any transcription
/// starts, so "first write" is the cached value when one exists.
pub(crate) fn record_host_cost_rate(cost_rate: f64) {
    if !cost_rate.is_finite() || cost_rate <= 0.0 {
        return;
    }
    HOST_COST_RATE.get_or_init(|| AtomicU64::new(cost_rate.to_bits()));
}

/// The host's measured speed, or `None` when the host has never been measured.
fn host_rate_per_unit() -> Option<f64> {
    HOST_COST_RATE
        .get()
        .map(|slot| f64::from_bits(slot.load(Ordering::Relaxed)))
        .filter(|value| value.is_finite() && *value > 0.0)
}

/// Units per second to size budgets with: the host's measurement when present,
/// otherwise the fallback constant fitted on the development machine.
///
/// Note this is a DIVISOR. It is measured as `units / elapsed`, so a faster host
/// reports a larger figure — and a faster host needs a *smaller* budget, so the
/// budget divides by it. Multiplying would invert the relationship and make fast
/// machines wait longer, not less.
fn cost_rate_for(measured: Option<f64>) -> f32 {
    measured
        .filter(|value| value.is_finite() && *value > 0.0)
        .map_or(COST_RATE_PER_UNIT, |value| value as f32)
}

/// The scale this process will actually use.
fn effective_cost_rate() -> f32 {
    cost_rate_for(host_rate_per_unit())
}

/// Times a fixed clip to measure this host's speed, returning cost units per
/// second.
///
/// Runs on CPU deliberately: the timeout budget has to hold for whichever device
/// a user is on, and CPU is the one every install can do. A GPU-only host would
/// calibrate too slowly, which the constant fallback already covers.
pub(crate) fn calibrate_host() -> Option<crate::settings::HostCalibration> {
    let cli = find_whisper_cli_path();
    if !cli.exists() {
        eprintln!("calibration: whisper-cli missing — using the fallback timeout scale");
        return None;
    }
    let tmp = unique_temp_path("calib.wav");
    let _guard = scopeguard::guard(tmp.clone(), |p| {
        let _ = std::fs::remove_file(&p);
    });
    if let Err(e) = std::fs::write(&tmp, CALIBRATION_PROBE_WAV) {
        eprintln!("calibration: cannot stage probe wav ({e:#}) — using the fallback scale");
        return None;
    }
    let Ok((samples, _)) = crate::audio_decode::decode_to_16k_mono(&tmp) else {
        eprintln!("calibration: cannot decode probe wav — using the fallback scale");
        return None;
    };
    let clip_secs = samples.len() as f32 / 16000.0;
    if clip_secs <= 0.0 {
        eprintln!("calibration: empty probe clip — using the fallback scale");
        return None;
    }

    let started = std::time::Instant::now();
    // The inner call bypasses the coverage retry so the timing reflects one run.
    if let Err(e) = transcribe_via_cli_inner(
        &samples,
        CALIBRATION_MODEL,
        None,
        None,
        false,
        GpuProbeMode::Cpu,
    ) {
        eprintln!("calibration: probe transcription failed ({e:#}) — using the fallback scale");
        return None;
    }
    let elapsed = started.elapsed().as_secs_f32();
    if elapsed <= 0.0 {
        return None;
    }

    // The budget is `clip_secs * units * rate`, so the measured rate is
    // `elapsed / (clip_secs * units)` — seconds of wall-clock per audio-second
    // per cost unit. A faster host measures a smaller rate, and therefore needs a
    // smaller budget.
    let cost_rate = f64::from(elapsed) / (f64::from(clip_secs) * f64::from(model_cost_units(CALIBRATION_MODEL)));
    record_host_cost_rate(cost_rate);
    eprintln!(
        "calibration: {} took {elapsed:.2}s for {clip_secs:.1}s of audio \
         -> {cost_rate:.4} s/audio-s/unit (fallback is {COST_RATE_PER_UNIT:.4})",
        CALIBRATION_MODEL
    );
    Some(crate::settings::HostCalibration {
        cost_rate,
        whisper_version: whisper_cli_version(),
        calibration_rev: CALIBRATION_REV,
        probe_audio_secs: clip_secs,
    })
}

/// Model used to measure the host: the cheapest one, so the one-off cost is small.
const CALIBRATION_MODEL: &str = "ggml-tiny.bin";

/// Relative inference cost of `model_file`, in arbitrary units.
///
/// Deliberately NOT seconds. Three attempts to derive wall-clock from the ggml
/// architecture (encoder weight x mel count, encoder + decoder terms, and file
/// size) all missed by up to 47% against the five models measured on a Vega 8 —
/// the data does not support a formula. `large-v3-turbo` is the counterexample:
/// 1.01x `medium`'s file size but ~1.5x its cost, because it has 32 encoder
/// layers against 24 and 128 mel bands against 80.
///
/// So cost is expressed relative to `tiny` and converted to seconds by
/// `COST_RATE_PER_UNIT`, which a host calibration is expected to replace.
///
/// Matched by longest prefix so `.en` and multilingual variants of the same size
/// resolve alike. Unknown models take `large`'s weight, the largest in the
/// allow-list, so an unrecognised file gets headroom rather than a ceiling that
/// kills it mid-encode.
fn model_cost_units(model_file: &str) -> f32 {
    MODEL_COST_UNITS
        .iter()
        .filter(|(prefix, _)| model_file.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len())
        .map_or(50.3, |(_, units)| *units)
}

/// Timeout for `whisper-cli`: `max(MIN, clip_secs * cost_units * k * safety)`.
///
/// Both clip length and model size matter, and the model term dominates: on a
/// Vega 8, `medium` needed 131s for a 7.5s clip where `tiny` needed 4.0s. A flat
/// clip-length budget cannot express that, and the 30s floor it used to apply
/// killed every model above `base`. `device_factor` halves the budget on the GPU
/// path, where the same work measured ~2x faster.
fn transcribe_timeout(clip_secs: f32, model_file: &str, mode: GpuProbeMode) -> Duration {
    const MIN_TIMEOUT_SECS: f32 = 30.0;
    let device_factor = if mode == GpuProbeMode::Cpu { 1.0 } else { 0.5 };
    let budget = clip_secs.max(1.0)
        * model_cost_units(model_file)
        * effective_cost_rate()
        * TIMEOUT_SAFETY_FACTOR
        * device_factor;
    Duration::from_secs_f32(budget.max(MIN_TIMEOUT_SECS))
}

// ─────────────────────────────────────────────────────────────────────────────
// GPU verification + coverage guard — a GPU backend can initialize correctly
// yet compute wrong transcripts with exit 0 (observed: Vulkan0 on AMD Vega 8
// truncates 6.5s clips to 2s and substitutes sentences, while `-ng` CPU output
// is exact). Init checks can't catch that, so the GPU path is verified by
// OUTPUT: a bundled probe clip plus per-job segment coverage.
// ─────────────────────────────────────────────────────────────────────────────

/// Model used for the GPU self-test canary (smallest = fastest + most fragile,
/// so a pass here generalizes to larger models sharing the same kernels).
pub(crate) const GPU_PROBE_MODEL: &str = "ggml-tiny.bin";
/// Ground-truth transcript of the embedded probe clip (`test/speech_test.wav`)
/// as transcribed on CPU. The GPU candidate must resemble the whole sentence,
/// not merely contain a phrase — a broken Vulkan backend confabulates fluent,
/// full-length text that sails past substring checks.
pub(crate) const GPU_PROBE_REFERENCE: &str =
    "Hello this is a test of the dictation pipeline. Please transcribe this sentence correctly.";
/// Minimum word-level similarity for a GPU probe pass. 0.8 tolerates
/// tiny-model filler drift while rejecting fluent confabulations.
pub(crate) const GPU_PROBE_MIN_SIMILARITY: f32 = 0.8;
/// Self-test logic revision, persisted alongside the verdict (see
/// `GpuProbeVerdict::probe_rev`). Bump when the probe or its matching rule
/// changes so stale verdicts from older logic are re-probed instead of
/// trusted. History: 1 = guarded wrapper (bug: coverage retry laundered
/// broken-GPU output into a pass); 2 = raw inner output; 3 = fail-closed
/// skips (bug: missing probe model returned GPU-allowed, poisoning the
    /// cache and every later run, including dev); 4 = similarity threshold
    /// (bug: phrase-contains passed fluent GPU confabulations); 5 = fp16/fp32
/// ladder (a Vulkan driver can advertise fp16 and compute it wrongly, which
      /// corrupted every transcription while looking like plausible text; the
      /// verdict now records which mode passed instead of a bare bool); 6 = cache
      /// hit restores the recorded mode (bug: a reused verdict skipped the probe
      /// body, so the fp32 workaround was dropped and the child silently ran on
      /// the fp16 kernels the probe had already rejected).
      pub(crate) const GPU_PROBE_REV: u32 = 6;
/// Probe audio, embedded at compile time so no runtime fixture file is needed.
const GPU_PROBE_WAV: &[u8] = include_bytes!("test/speech_test.wav");

/// Minimum clip length (secs) for the coverage guard — short utterances can
/// legitimately cover a fraction of their window; only long clips with sparse
/// coverage are suspicious.
const COVERAGE_MIN_AUDIO_SECS: f32 = 6.0;
/// Segment-coverage floor: retry on CPU when timestamped segments cover less
/// than half of a long clip (observed failure: 2.0s of segments from 6.5s).
const COVERAGE_MIN_RATIO: f32 = 0.5;
/// RMS below this counts as digital silence (skip the coverage retry — an
/// empty transcript is the correct answer for silence).
const SILENCE_RMS_THRESHOLD: f32 = 0.01;

/// Lowercase alphanumeric-word normalization for transcript comparison.
pub(crate) fn normalize_for_match(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Word-level similarity in [0,1] after `normalize_for_match`: 1 minus the
/// Levenshtein distance over words, normalized by the longer side. Empty
/// output scores 0 (a silent GPU backend must never pass).
pub(crate) fn word_similarity(output: &str, reference: &str) -> f32 {
    // Bind both normalized strings first so the word slices stay alive.
    let output_norm = normalize_for_match(output);
    let reference_norm = normalize_for_match(reference);
    let a: Vec<&str> = output_norm.split(' ').filter(|w| !w.is_empty()).collect();
    let b: Vec<&str> = reference_norm.split(' ').filter(|w| !w.is_empty()).collect();
    if a.is_empty() || b.is_empty() {
        return if a.is_empty() && b.is_empty() { 1.0 } else { 0.0 };
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for x in &a {
        curr[0] = prev[0] + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = usize::from(x != y);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let distance = prev[b.len()];
    1.0 - distance as f32 / a.len().max(b.len()) as f32
}

/// True when GPU probe output resembles the reference transcript.
/// Replaces the old phrase-contains check, which passed fluent confabulations.
pub(crate) fn probe_text_matches(output: &str) -> bool {
    word_similarity(output, GPU_PROBE_REFERENCE) >= GPU_PROBE_MIN_SIMILARITY
}

/// End timestamp (secs) of one `[HH:MM:SS.mmm --> HH:MM:SS.mmm]` segment line.
fn parse_segment_end(line: &str) -> Option<f32> {
    let t = line.trim().strip_prefix('[')?;
    let (_, end) = t.split_once("-->")?;
    // Cut at the first `]` — transcript text follows it on the same line.
    let end = end.split(']').next()?.trim();
    let mut it = end.split(':');
    let h: f32 = it.next()?.parse().ok()?;
    let m: f32 = it.next()?.parse().ok()?;
    let s: f32 = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some(h * 3600.0 + m * 60.0 + s)
}

/// Fraction of the clip covered by timestamped segments (0.0 when none).
fn segment_coverage(stdout: &str, audio_secs: f32) -> f32 {
    if audio_secs <= 0.0 {
        return 0.0;
    }
    let max_end = stdout
        .lines()
        .filter_map(parse_segment_end)
        .fold(0.0f32, f32::max);
    (max_end / audio_secs).min(1.0)
}

/// True when the samples carry real signal (not digital silence).
fn audio_is_audible(samples: &[f32]) -> bool {
    if samples.is_empty() {
        return false;
    }
    let mean_sq = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    mean_sq.sqrt() > SILENCE_RMS_THRESHOLD
}

/// whisper-cli.exe is a console-subsystem binary: spawned plainly, every run
/// pops a visible console window — and users close it, killing transcription
/// mid-flight. Hide it (stdout/stderr are redirected to files everywhere).
pub(crate) fn hidden_whisper_command(cli: &PathBuf) -> Command {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut cmd = Command::new(cli);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// `whisper-cli --version` → e.g. `"1.9.4-dev"`, or `"unknown"` when the
/// binary is missing, hangs, or prints an unparsable banner.
pub(crate) fn whisper_cli_version() -> String {
    const UNKNOWN: &str = "unknown";
    let cli = find_whisper_cli_path();
    if !cli.exists() {
        return UNKNOWN.into();
    }
    let mut child = match hidden_whisper_command(&cli)
        .arg("--version")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return UNKNOWN.into(),
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let ok = child
        .wait_timeout(Duration::from_secs(15))
        .ok()
        .flatten()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = child.kill();
        let _ = child.wait();
        return UNKNOWN.into();
    }
    let mut combined = String::new();
    if let Some(mut p) = stdout {
        let _ = std::io::Read::read_to_string(&mut p, &mut combined);
    }
    if let Some(mut p) = stderr {
        let _ = std::io::Read::read_to_string(&mut p, &mut combined);
    }
    combined
        .lines()
        .find_map(|l| l.split("whisper.cpp version:").nth(1))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(UNKNOWN)
        .to_string()
}

/// GPU self-test canary: transcribes the embedded probe clip on the GPU path
/// and checks for the reference phrase. Returns true when GPU output is
/// trusted (pass) OR when the probe cannot run (missing binary/model — keep
/// today's permissive behavior); false only on a definitive mismatch or GPU
/// execution error. Runs once per binary version from a background thread.
pub(crate) fn run_gpu_probe() -> bool {
    let cli = find_whisper_cli_path();
    if !cli.exists() {
        eprintln!("gpu probe: whisper-cli missing — GPU denied (nothing to verify against)");
        return false;
    }
    if !find_whisper_model_path_for_file(GPU_PROBE_MODEL).exists() {
        eprintln!(
            "gpu probe: {GPU_PROBE_MODEL} missing — GPU denied (nothing to verify against)"
        );
        return false;
    }
    // Decode through the real preprocessing path so the probe exercises what
    // production transcriptions exercise.
    let tmp = unique_temp_path("probe.wav");
    let _guard = scopeguard::guard(tmp.clone(), |p| {
        let _ = std::fs::remove_file(&p);
    });
    if let Err(e) = std::fs::write(&tmp, GPU_PROBE_WAV) {
        eprintln!("gpu probe: cannot stage probe wav ({e:#}) — GPU denied");
        return false;
    }
    let samples = match crate::audio_decode::decode_to_16k_mono(&tmp) {
        Ok((samples, _)) => samples,
        Err(e) => {
            eprintln!("gpu probe: cannot decode probe wav ({e:#}) — GPU denied");
            return false;
        }
    };
    // Ladder, cheapest-correct first. A Vulkan driver that advertises fp16 can
    // still compute it wrongly, and the symptom is plausible-but-wrong text
    // rather than a crash — so the only trustworthy signal is comparing output
    // against the known-good reference. Try fp16 for full speed; if it fails,
    // retry with f32, which costs throughput but restores bit-identical output.
    //
    // Each rung calls the INNER function deliberately — the probe must judge raw
    // GPU output. The verified wrapper would retry on CPU and launder a
    // broken-GPU result into a pass.
    for mode in [GpuProbeMode::GpuF16, GpuProbeMode::GpuF32] {
        match transcribe_via_cli_inner(&samples, GPU_PROBE_MODEL, None, None, true, mode)
            .map(|(text, _, _)| text)
        {
            Ok(text) if probe_text_matches(&text) => {
                if mode == GpuProbeMode::GpuF16 {
                    eprintln!("gpu probe: PASS in fp16 — GPU enabled");
                } else {
                    eprintln!("gpu probe: PASS in fp32 (fp16 kernels miscompute on this driver) — GPU enabled");
                }
                record_gpu_mode(mode);
                return true;
            }
            Ok(text) => {
                eprintln!("gpu probe: {mode:?} FAIL (GPU output {text:?} lacks reference phrase)");
            }
            Err(e) => {
                eprintln!("gpu probe: {mode:?} errored ({e:#})");
            }
        }
    }

    eprintln!("gpu probe: no GPU mode produced correct output — falling back to CPU");
    record_gpu_mode(GpuProbeMode::Cpu);
    false
}

/// The compute path the GPU probe cleared, for this process. Defaults to `Cpu`
/// so a transcription that starts before the probe finishes cannot accidentally
/// take a GPU path nothing has verified.
static PROBED_GPU_MODE: OnceLock<AtomicU8> = OnceLock::new();

impl GpuProbeMode {
    const fn as_u8(self) -> u8 {
        match self {
            Self::Cpu => 0,
            Self::GpuF16 => 1,
            Self::GpuF32 => 2,
        }
    }

    const fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::GpuF16,
            2 => Self::GpuF32,
            _ => Self::Cpu,
        }
    }
}

/// Records the mode the probe cleared. Called by `run_gpu_probe` for each rung it
/// tries, and by `seed_gpu_mode_from_cache` when a stored verdict is reused.
fn record_gpu_mode(mode: GpuProbeMode) {
    PROBED_GPU_MODE
        .get_or_init(|| AtomicU8::new(mode.as_u8()))
        .store(mode.as_u8(), Ordering::Relaxed);
}

/// Restores the probe's compute path from a cached verdict.
///
/// Without this, a launch that reuses the stored verdict never runs the probe, so
/// `PROBED_GPU_MODE` stays uninitialized and `probed_gpu_mode()` reports `Cpu` —
/// which silently drops the fp32 workaround and puts the child back on the
/// miscomputing fp16 kernels. The verdict is only reused when `mode` was itself
/// persisted by this same revision, so the recorded value is trustworthy.
pub(crate) fn seed_gpu_mode_from_cache(mode: GpuProbeMode) {
    record_gpu_mode(mode);
}

/// Serialized form of `PROBED_GPU_MODE`, defaulting to `Cpu` while unprobed.
pub(crate) fn probed_gpu_mode() -> GpuProbeMode {
    PROBED_GPU_MODE
        .get()
        .map_or(GpuProbeMode::Cpu, |m| {
GpuProbeMode::from_u8(m.load(Ordering::Relaxed))
        })
}

/// Runs `whisper-cli` on the given 16k mono samples and returns the transcript.
///
/// Design notes:
/// - stdout/stderr are redirected to temp files (NOT pipes) so a long clip that
///   produces >pipe-buffer output can't deadlock the `wait_timeout` loop.
/// - Timeout scales with clip length via `transcribe_timeout()`: the floor is
///   30s (not 15s) because Chrome sharing the Vega 8 iGPU has been measured to
///   push a 2.8s clip past the old 15s floor — a legitimate dictation was killed
///   mid-encode. The floor is a safety net against true hangs, not a performance
///   budget, so it must clear the slowest realistic contention case.
/// - `use_gpu` selects `--device 0` (GPU) vs `-ng` (CPU). The GPU path is
///   trusted only after `run_gpu_probe` verifies output correctness; the
///   coverage guard retries once on CPU when GPU segments under-cover audio.
/// - `--device 0` is gated on the `Vulkan0 backend` log line: on this hardware
///   the CPU fallback is ~30× slower, so a silent fallback would look like a hang.
/// - All temp files are removed on every exit path via scopeguard.
fn transcribe_via_cli_inner(
    samples: &[f32],
    model_file: &str,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    use_gpu: bool,
    mode: GpuProbeMode,
) -> Result<(String, f32, Vec<WhisperSegment>)> {
    let cli = find_whisper_cli_path();
    if !cli.exists() {
        anyhow::bail!(
            "whisper-cli not found at {} — build it per BUILD_WHISPER_CLI.md or place whisper-cli.exe next to OffRecord.exe",
            cli.display()
        );
    }
    let file = if model_file.trim().is_empty() {
        WHISPER_MODEL_PATH
    } else {
        model_file.trim()
    };
    let model = find_whisper_model_path_for_file(file);
    if !model.exists() {
        anyhow::bail!(
            "Whisper model not found: {} — check models/{} (download it in Settings)",
            model.display(),
            file
        );
    }

    let temp_wav = write_temp_wav_16k(samples)?;
    let temp_out = unique_temp_path("out.txt");
    let temp_err = unique_temp_path("err.txt");
    let _guard_wav = scopeguard::guard(temp_wav.clone(), |p| {
        let _ = std::fs::remove_file(&p);
    });
    let _guard_out = scopeguard::guard(temp_out.clone(), |p| {
        let _ = std::fs::remove_file(&p);
    });
    let _guard_err = scopeguard::guard(temp_err.clone(), |p| {
        let _ = std::fs::remove_file(&p);
    });

    let clip_secs = samples.len() as f32 / 16000.0;
    let timeout = transcribe_timeout(clip_secs, model_file, mode);
    let device_desc = match (use_gpu, mode) {
        (false, _) => "-ng (CPU)".to_string(),
        (true, GpuProbeMode::GpuF32) => "--device 0 (fp32)".to_string(),
        (true, _) => "--device 0".to_string(),
    };
    println!(
        "whisper-cli: spawning {} -m {} -f {} {} (clip {:.1}s, timeout {:.0}s)",
        cli.display(),
        model.display(),
        temp_wav.display(),
        device_desc,
        clip_secs,
        timeout.as_secs_f32()
    );

    let out_file = std::fs::File::create(&temp_out)
        .with_context(|| format!("failed to create {} for stdout redirect", temp_out.display()))?;
    let err_file = std::fs::File::create(&temp_err)
        .with_context(|| format!("failed to create {} for stderr redirect", temp_err.display()))?;

    let mut cmd = hidden_whisper_command(&cli);
    // Some Vulkan drivers advertise fp16 but compute it incorrectly, silently
    // corrupting every transcription. Only the fp32 probe mode clears that, so
    // the env var is scoped to this child rather than set app- or system-wide.
    if use_gpu && mode == GpuProbeMode::GpuF32 {
        cmd.env(VK_DISABLE_F16, "1");
    }
    cmd.arg("-m").arg(&model);
    cmd.arg("-f").arg(&temp_wav);
    cmd.arg("-t").arg(thread_count().to_string());
    if use_gpu {
        cmd.arg("--device").arg("0");
    } else {
        // Verified-fallback path (see run_gpu_probe): CPU inference is slow
        // but correct where a GPU backend silently degrades output.
        cmd.arg("-ng");
    }
    // Greedy decoding (best_of=1, beam=1) + no temperature fallback. CRITICAL:
    // whisper-cli's defaults (beam 5 + fallback) take ~20s AND hallucinate on
    // real speech on this Vega 8; greedy matches the old in-process path and
    // transcribes 6.5s of speech in ~3.2s.
    cmd.arg("-bo").arg("1");
    cmd.arg("-bs").arg("1");
    cmd.arg("-nf");
    if let Some(lang) = language {
        cmd.arg("-l").arg(lang);
    }
    if let Some(prompt) = initial_prompt {
        let trimmed = prompt.trim();
        if !trimmed.is_empty() {
            cmd.arg("--prompt").arg(trimmed);
        }
    }
    let mut child = cmd
        .stdout(std::process::Stdio::from(out_file))
        .stderr(std::process::Stdio::from(err_file))
        .spawn()
        .with_context(|| format!("failed to spawn {}", cli.display()))?;

    let wait = child
        .wait_timeout(timeout)
        .context("failed to wait for whisper-cli")?;
    let status = match wait {
        Some(s) => s,
        None => {
            // Hung — kill and bail rather than wedging the daemon.
            let _ = child.kill();
            let _ = child.wait();
            let partial_err = std::fs::read_to_string(&temp_err).unwrap_or_default();
            anyhow::bail!(
                "whisper-cli timed out after {:.0}s (clip {:.1}s) — killed. stderr tail:\n{}",
                timeout.as_secs_f32(),
                clip_secs,
                &partial_err[partial_err.len().saturating_sub(2000)..]
            );
        }
    };

    // Read back the redirected output (files are fully flushed by process exit).
    let stdout = std::fs::read_to_string(&temp_out).unwrap_or_default();
    let stderr = std::fs::read_to_string(&temp_err).unwrap_or_default();

    // Vulkan log-gate: whisper.cpp prints `using Vulkan0 backend` on stderr when
    // `--device 0` succeeds. If absent on the GPU path, this is a CPU fallback
    // (≈130s on this hardware) — surface a visible warning instead of silently
    // regressing. (Skipped on the verified-fallback CPU path, where absence
    // is expected.)
    let saw_vulkan = stderr_has_vulkan_backend(&stderr);
    if use_gpu && !saw_vulkan {
        eprintln!(
            "WARN: whisper-cli stderr did not contain Vulkan backend line — possible CPU fallback (will be ~30× slower). stderr tail:\n{}",
            &stderr[stderr.len().saturating_sub(2000)..]
        );
        // Proceed — transcript may still be valid, but the warning makes a driver/GPU
        // regression visible rather than looking like a hang.
    }

    if !status.success() {
        // An out-of-memory abort is not a generic failure: the driver refused an
        // allocation and llama.cpp hit GGML_ASSERT, so waiting longer cannot help.
        // Name the cause so the UI can suggest CPU rather than showing a raw exit
        // code the user cannot act on.
        if is_out_of_memory_failure(&stderr) {
            let peak_mb =
                model_requirements(&model).peak_bytes.unwrap_or(0) / (1024 * 1024);
            anyhow::bail!(
                "whisper-cli ran out of memory ({status}). This model needs about {peak_mb} MB \
                 and the driver could not allocate it. Switch Transcription device to CPU in \
                 Settings, or choose a smaller model."
            );
        }
        anyhow::bail!(
            "whisper-cli failed ({}): stdout tail {:?} stderr tail {:?}",
            status,
            &stdout[stdout.len().saturating_sub(500)..],
            &stderr[stderr.len().saturating_sub(1000)..]
        );
    }

    let transcript = parse_whisper_output(&stdout, &stderr);
    let segments = parse_whisper_segments(&stdout, &stderr);
    let coverage = segment_coverage(&stdout, clip_secs);
    Ok((transcript, coverage, segments))
}

/// Verified entry point for local transcription: runs the raw CLI call, then
/// applies the coverage guard (GPU path only). Returns the transcript plus
/// the timestamped segments of the winning run (for speaker-label merging);
/// the guard retries once on CPU when GPU segments under-cover audible audio.
/// Use `transcribe_via_cli_inner` directly only when the RAW backend output
/// is needed (e.g. `run_gpu_probe`, which must see un-laundered GPU output).
pub(crate) fn transcribe_via_cli(
    samples: &[f32],
    model_file: &str,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    use_gpu: bool,
    mode: GpuProbeMode,
) -> Result<(String, Vec<WhisperSegment>)> {
    let clip_secs = samples.len() as f32 / 16000.0;
    let (transcript, coverage, segments) =
        transcribe_via_cli_inner(samples, model_file, language, initial_prompt, use_gpu, mode)?;
    // Coverage guard (GPU path only): a silently-degraded GPU backend returns
    // exit 0 with truncated output (observed: 2.0s of segments from a 6.5s
    // clip). Timestamped-segment coverage far below the audio length on
    // audible, non-trivial audio means the transcript can't be trusted —
    // retry once on CPU. False positives cost one extra CLI call and still
    // return a transcript; they never corrupt output (the retry calls the
    // inner function directly, so it cannot recurse).
    if use_gpu
        && clip_secs >= COVERAGE_MIN_AUDIO_SECS
        && audio_is_audible(samples)
        && coverage < COVERAGE_MIN_RATIO
    {
        eprintln!(
            "whisper-cli: low segment coverage on GPU path — retrying once on CPU"
        );
        let (cpu_transcript, _, cpu_segments) =
            transcribe_via_cli_inner(samples, model_file, language, initial_prompt, false, GpuProbeMode::Cpu)?;
        return Ok((cpu_transcript, cpu_segments));
    }
    Ok((transcript, segments))
}

// ─────────────────────────────────────────────────────────────────────────────
// Provider abstraction — local vs cloud (groq/openai/openrouter), single hotkey
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) trait WhisperProvider: Send + Sync {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String>;

    /// Timestamped segments alongside the transcript when the backend can
    /// provide them. Default is None (cloud providers post plain-JSON
    /// transcriptions); local CLI output carries `[START --> END]` lines.
    fn transcribe_segments(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<Option<(String, Vec<WhisperSegment>)>> {
        let _ = (samples, language, prompt);
        Ok(None)
    }
}

pub(crate) struct LocalProvider {
    pub model_file: String,
    pub use_gpu: bool,
    /// GPU compute path to request. Ignored when `use_gpu` is false, since the
    /// CPU path never sets `VK_DISABLE_F16`.
    pub gpu_mode: GpuProbeMode,
}

impl WhisperProvider for LocalProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        Ok(
            transcribe_via_cli(samples, &self.model_file, language, prompt, self.use_gpu, self.gpu_mode)?.0,
        )
    }

    fn transcribe_segments(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<Option<(String, Vec<WhisperSegment>)>> {
        Ok(Some(transcribe_via_cli(
            samples,
            &self.model_file,
            language,
            prompt,
            self.use_gpu,
            self.gpu_mode,
        )?))
    }
}

pub(crate) fn cloud_model_allowed(model: &str) -> bool {
    const CLOUD_ALLOW: &[&str] = &[
        "whisper-large-v3",
        "whisper-large-v3-turbo",
        "distil-whisper-large-v3-en",
        "whisper-1",
        "gpt-4o-transcribe",
        "gpt-4o-mini-transcribe",
        "openai/whisper-large-v3",
        "openai/whisper-1",
        "openai/gpt-4o-transcribe",
    ];
    CLOUD_ALLOW.contains(&model) || is_allowed_model(model)
}

pub(crate) struct GroqProvider {
    pub model: String,
    pub api_key: String,
}
pub(crate) struct OpenAIProvider {
    pub model: String,
    pub api_key: String,
}
pub(crate) struct OpenRouterProvider {
    pub model: String,
    pub api_key: String,
}

fn cloud_transcribe(
    provider: &str,
    model: &str,
    api_key: &str,
    samples: &[f32],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<String> {
    if !cloud_model_allowed(model) && !is_allowed_model(model) {
        anyhow::bail!("Model not in allow-list: {model}");
    }
    let url = match provider {
        "groq" => "https://api.groq.com/openai/v1/audio/transcriptions",
        "openai" => "https://api.openai.com/v1/audio/transcriptions",
        "openrouter" => "https://openrouter.ai/api/v1/audio/transcriptions",
        _ => anyhow::bail!("Unknown provider: {provider}"),
    };
    if !(url.starts_with("https://api.groq.com/")
        || url.starts_with("https://api.openai.com/")
        || url.starts_with("https://openrouter.ai/"))
    {
        anyhow::bail!("Invalid provider URL");
    }

    // Write temp WAV for upload (same 16k mono as local)
    let wav_path = write_temp_wav_16k(samples)?;
    let _guard = scopeguard::guard(wav_path.clone(), |p| {
        let _ = std::fs::remove_file(&p);
    });
    let wav_bytes = std::fs::read(&wav_path).context("read temp wav for upload")?;

    let client = reqwest::blocking::Client::builder()
        .timeout(transcribe_timeout(
            samples.len() as f32 / 16000.0,
            model,
            GpuProbeMode::Cpu,
        ))
        .build()
        .context("build reqwest client")?;

    let file_part = reqwest::blocking::multipart::Part::bytes(wav_bytes)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .context("mime")?;

    let mut form = reqwest::blocking::multipart::Form::new()
        .part("file", file_part)
        .text("model", model.to_string());
    if let Some(lang) = language {
        if !lang.trim().is_empty() {
            form = form.text("language", lang.to_string());
        }
    }
    if let Some(p) = prompt {
        let t = p.trim();
        if !t.is_empty() {
            form = form.text("prompt", t.to_string());
        }
    }
    let resp = client
        .post(url)
        .bearer_auth(api_key)
        .multipart(form)
        .send()
        .context("cloud transcribe request failed")?;

    let status = resp.status();
    let body = resp.text().context("read cloud response")?;
    if !status.is_success() {
        anyhow::bail!("{provider} {status}: {body}");
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
        if let Some(t) = v.get("text").and_then(|x| x.as_str()) {
            return Ok(t.to_string());
        }
    }
    Ok(body.trim().trim_matches('"').to_string())
}

impl WhisperProvider for GroqProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        cloud_transcribe("groq", &self.model, &self.api_key, samples, language, prompt)
    }
}
impl WhisperProvider for OpenAIProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        cloud_transcribe("openai", &self.model, &self.api_key, samples, language, prompt)
    }
}
impl WhisperProvider for OpenRouterProvider {
    fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String> {
        cloud_transcribe("openrouter", &self.model, &self.api_key, samples, language, prompt)
    }
}

pub(crate) fn provider_for(
    provider: &str,
    model_file: &str,
    use_gpu: bool,
) -> Result<Box<dyn WhisperProvider>> {
    match provider {
        "local" => Ok(Box::new(LocalProvider {
            model_file: model_file.to_string(),
            use_gpu,
            gpu_mode: probed_gpu_mode(),
        })),
        "groq" => {
            let key = get_api_key("groq").context("No API key for groq — set it in Settings")?;
            Ok(Box::new(GroqProvider {
                model: model_file.to_string(),
                api_key: key,
            }))
        }
        "openai" => {
            let key = get_api_key("openai").context("No API key for openai — set it in Settings")?;
            Ok(Box::new(OpenAIProvider {
                model: model_file.to_string(),
                api_key: key,
            }))
        }
        "openrouter" => {
            let key =
                get_api_key("openrouter").context("No API key for openrouter — set it in Settings")?;
            Ok(Box::new(OpenRouterProvider {
                model: model_file.to_string(),
                api_key: key,
            }))
        }
        _ => anyhow::bail!("Unknown whisper provider: {provider}"),
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    fn load_test_wav_16k(path: &Path) -> Result<Vec<f32>> {
        let mut reader = hound::WavReader::open(path).with_context(|| format!("failed to open WAV: {}", path.display()))?;
        let spec = reader.spec();
        if spec.sample_rate != 16000 || spec.channels != 1 {
            anyhow::bail!("expected 16k mono, got {}Hz x {}ch", spec.sample_rate, spec.channels);
        }
        let samples: Vec<f32> = reader.samples::<i16>().map(|s| s.map(|v| v as f32 / 32768.0)).collect::<Result<Vec<_>, _>>().context("failed to decode WAV samples")?;
        if samples.is_empty() { anyhow::bail!("audio file contains no samples: {}", path.display()); }
        Ok(samples)
    }
    #[test] fn strip_timestamp_prefix_should_remove_timestamp_and_keep_text() { assert_eq!(strip_timestamp_prefix("[00:00:00.000 --> 00:00:03.600]   Hello world."), "Hello world."); assert_eq!(strip_timestamp_prefix("No timestamp line"), "No timestamp line"); }
    #[test] fn parse_whisper_output_should_join_timestamped_segments() { let out = "[00:00:00.000 --> 00:00:03.600]   Hello world.\n[00:00:03.600 --> 00:00:06.600]   Second sentence.\n"; assert_eq!(parse_whisper_output(out, ""), "Hello world. Second sentence."); }
    #[test] fn parse_whisper_output_should_ignore_log_lines() { let out = "whisper_print_timings: load time = 500 ms\n[00:00:00.000 --> 00:00:01.000]   Only speech\n"; assert_eq!(parse_whisper_output(out, ""), "Only speech"); }
    #[test] fn parse_whisper_output_should_return_empty_for_pure_nonspeech_tag() { assert_eq!(parse_whisper_output("[00:00:00.000 --> 00:00:10.000]   [BLANK_AUDIO]\n", ""), ""); assert_eq!(parse_whisper_output("[00:00:00.000 --> 00:00:10.000]   [Music]\n", ""), ""); assert_eq!(parse_whisper_output("[00:00:00.000 --> 00:00:02.920]   (clipper buzzing)\n", ""), ""); assert_eq!(parse_whisper_output("[00:00:00.000 --> 00:00:02.740]   (water splashing)\n", ""), ""); }
    #[test] fn parse_whisper_output_should_keep_tag_embedded_in_speech() { assert_eq!(parse_whisper_output("[00:00:00.000 --> 00:00:05.000]   Hello [inaudible] world\n", ""), "Hello [inaudible] world"); assert_eq!(parse_whisper_output("[00:00:00.000 --> 00:00:05.000]   Hello (coughing) world\n", ""), "Hello (coughing) world"); }
    #[test] fn is_pure_nonspeech_marker_should_match_both_bracket_styles() { assert!(is_pure_nonspeech_marker("[Music]")); assert!(is_pure_nonspeech_marker("[BLANK_AUDIO]")); assert!(is_pure_nonspeech_marker("(clipper buzzing)")); assert!(is_pure_nonspeech_marker("(water splashing)")); assert!(!is_pure_nonspeech_marker("Hello [inaudible] world")); assert!(!is_pure_nonspeech_marker("Hello (coughing) world")); assert!(!is_pure_nonspeech_marker("Hello world.")); assert!(!is_pure_nonspeech_marker("[Music] then hello")); assert!(!is_pure_nonspeech_marker("hello (coughing)")); assert!(!is_pure_nonspeech_marker("(coughing) hello (sneezing)")); assert!(!is_pure_nonspeech_marker("[Music] (coughing)")); }
    #[test] fn parse_whisper_output_should_keep_two_paren_spans_with_speech_between() { let out = "[00:00:00.000 --> 00:00:05.000]   (coughing) hello (sneezing)\n"; assert_eq!(parse_whisper_output(out, ""), "(coughing) hello (sneezing)"); }
    #[test] fn parse_whisper_output_should_fallback_to_stderr_when_stdout_empty() { let out = ""; let err = "whisper_print_timings: total time = 3.0s\n[00:00:00.000 --> 00:00:02.000]   From stderr\n"; assert_eq!(parse_whisper_output(out, err), "From stderr"); }
    #[test] fn transcribe_timeout_should_never_below_30s_floor() { assert_eq!(transcribe_timeout(1.0, "ggml-tiny.bin", GpuProbeMode::Cpu), Duration::from_secs(30)); assert_eq!(transcribe_timeout(2.8, "ggml-base.bin", GpuProbeMode::Cpu), Duration::from_secs(30)); }
    #[test] fn normalize_for_match_should_lowercase_and_strip_punctuation() { assert_eq!(normalize_for_match("Hello, THIS is a test... of the Dictation Pipeline!"), "hello this is a test of the dictation pipeline"); }
    #[test] fn probe_text_matches_should_accept_cpu_reject_truncated() { assert!(probe_text_matches("Hello this is a test of the Dictation Pipeline. Please transcribe this sentence correctly.")); assert!(!probe_text_matches("Hello, this test is a test.")); assert!(!probe_text_matches("")); }
    #[test] fn probe_text_matches_should_accept_minor_drift() { assert!(probe_text_matches("Hello this is a test of the dictation pipeline. Transcribe this sentence correctly.")); }
    #[test] fn probe_text_matches_should_reject_fluent_confabulation() { assert!(!probe_text_matches("Hello, this is Tessa Blime. Please subscribe and send it quickly.")); }
    #[test] fn word_similarity_should_score_identical_empty_and_partial() { assert_eq!(word_similarity("hello world", "hello world"), 1.0); assert_eq!(word_similarity("", "hello world"), 0.0); assert_eq!(word_similarity("", ""), 1.0); assert!(word_similarity("hello world", "hello there world") > 0.6); }
    #[test] fn parse_segment_end_should_parse_valid_reject_garbage() { assert_eq!(parse_segment_end("[00:00:00.000 --> 00:00:03.600]   Hello"), Some(3.6)); assert_eq!(parse_segment_end("[00:01:02.500 --> 00:01:05.680]   x"), Some(65.68)); assert_eq!(parse_segment_end("no timestamp here"), None); assert_eq!(parse_segment_end("[00:00:03.600]   missing arrow"), None); assert_eq!(parse_segment_end("whisper_print_timings: total time = 3.0s"), None); }
    #[test] fn segment_coverage_should_measure_span() { let out = "[00:00:00.000 --> 00:00:02.000]   Hello, this test is a test.\n"; assert!((segment_coverage(out, 6.5) - 2.0 / 6.5).abs() < 0.001); let full = "[00:00:00.000 --> 00:00:03.600]   a\n[00:00:03.600 --> 00:00:06.500]   b\n"; assert!((segment_coverage(full, 6.5) - 1.0).abs() < 0.001); assert_eq!(segment_coverage("", 6.5), 0.0); assert_eq!(segment_coverage(full, 0.0), 0.0); }
    #[test] fn audio_is_audible_should_reject_silence_and_empty() { assert!(!audio_is_audible(&[])); assert!(!audio_is_audible(&vec![0.0f32; 16000])); assert!(!audio_is_audible(&vec![0.001f32; 16000])); assert!(audio_is_audible(&vec![0.1f32; 16000])); }
    /// A flat clip-length multiplier cannot express the measured cost gap: on a
    /// Vega 8, `medium` needed 131s for a 7.5s clip where `tiny` needed 4.0s.
    /// Both must clear their budget, or a legitimate utterance gets killed.
    #[test] fn transcribe_timeout_should_scale_with_clip_length() {
        let m = "ggml-medium.bin";
        // budget = clip * 17.5 * 2.0 on CPU.
        // budget = clip * 32.8 units * 0.5316 s/unit * 2.0 safety, on CPU.
        assert_eq!(transcribe_timeout(10.0, m, GpuProbeMode::Cpu).as_secs(), 348);
        assert_eq!(transcribe_timeout(30.0, m, GpuProbeMode::Cpu).as_secs(), 1046);
        assert_eq!(transcribe_timeout(60.0, m, GpuProbeMode::Cpu).as_secs(), 2092);
    }

    #[test] fn transcribe_timeout_should_scale_with_model_size() {
        let clip = 7.5;
        let secs = |m: &str| transcribe_timeout(clip, m, GpuProbeMode::Cpu).as_secs_f32();
        // Measured on a Vega 8 for a 7.5s clip on CPU. tiny and base finish well
        // inside the 30s floor, so their budgets are equal there by design; the
        // assertion is that no budget ever falls below what it must cover.
        let required = [
            ("ggml-tiny.bin", 4.0_f32),
            ("ggml-base.bin", 8.4),
            ("ggml-small.bin", 43.0),
            ("ggml-medium.bin", 131.2),
        ];
        let mut previous = 0.0;
        for (model, measured) in required {
            let budget = secs(model);
            assert!(budget >= measured, "{model} budget {budget}s must cover measured {measured}s");
            assert!(budget >= previous, "{model} budget must not regress from the smaller model");
            previous = budget;
        }
        // Ordering still holds among models that clear the floor.
        assert!(secs("ggml-base.bin") < secs("ggml-small.bin"));
        assert!(secs("ggml-small.bin") < secs("ggml-medium.bin"));
    }

    /// The regression this whole change exists for: `small` and `medium` were
    /// killed at a 30s ceiling. Both must now clear it on every device.
    #[test] fn transcribe_timeout_should_let_large_models_finish() {
        let clip = 7.5;
        for model in ["ggml-small.bin", "ggml-medium.bin", "ggml-distil-medium.en.bin"] {
            for mode in [GpuProbeMode::Cpu, GpuProbeMode::GpuF16, GpuProbeMode::GpuF32] {
                let t = transcribe_timeout(clip, model, mode);
                assert!(
                    t > Duration::from_secs(30),
                    "{model} on {mode:?} must exceed the old 30s ceiling, got {t:?}"
                );
            }
        }
    }

    #[test] fn transcribe_timeout_should_halve_budget_on_gpu() {
        let m = "ggml-medium.bin";
        assert_eq!(
            transcribe_timeout(10.0, m, GpuProbeMode::GpuF16),
            transcribe_timeout(10.0, m, GpuProbeMode::Cpu) / 2
        );
    }

    /// `.en` and multilingual variants of the same size must resolve identically,
    /// otherwise a suffixed filename silently falls back to the worst-case cost.
    #[test] fn model_cost_should_match_prefix_regardless_of_suffix() {
        assert_eq!(model_cost_units("ggml-small.en.bin"), model_cost_units("ggml-small.bin"));
        assert_eq!(model_cost_units("ggml-base.en.bin"), model_cost_units("ggml-base.bin"));
        assert_eq!(model_cost_units("ggml-tiny.en.bin"), model_cost_units("ggml-tiny.bin"));
        // Unknown files get worst-case headroom rather than the 30s floor.
        assert_eq!(model_cost_units("ggml-unknown.bin"), 50.3);
    }

    /// The regression the relative-units table exists for: `large` used to share
    /// `medium`'s cost, so large-v3 was killed at a 93s ceiling while needing
    /// more than twice that.
    #[test]
    fn large_models_should_cost_more_than_medium() {
        assert!(model_cost_units("ggml-large-v3.bin") > model_cost_units("ggml-medium.bin"));
        assert!(model_cost_units("ggml-large-v3-turbo.bin") > model_cost_units("ggml-medium.bin"));
        assert!(
            model_cost_units("ggml-large-v3.bin") <= model_cost_units("ggml-unknown.bin"),
            "the unknown-model fallback must be at least the worst known model"
        );
    }

    /// ggml writes its magic as a native-endian uint32, so little-endian hosts
    /// store it reversed as `"lmgg"`. Comparing against `b"ggml"` rejects every
    /// real model file on Windows.
    #[test]
    fn real_model_files_should_parse() {
        for model in [
            "ggml-tiny.bin",
            "ggml-base.en.bin",
            "ggml-small.en.bin",
            "ggml-medium.en.bin",
        ] {
            let path = find_whisper_model_path_for_file(model);
            if !path.exists() {
                continue;
            }
            let requirements = model_requirements(&path);
            assert!(requirements.is_recognised(), "{model} should parse; magic rejected");
            assert!(
                requirements.peak_bytes.unwrap_or(0) >= requirements.file_bytes,
                "{model} peak must cover its weights"
            );
        }
    }

    #[test]
    fn header_parse_should_reject_foreign_and_truncated_files() {
        assert!(HeaderVocab::parse(b"").is_none());
        assert!(HeaderVocab::parse(b"not a whisper model at all!!").is_none());
        let mut short = vec![0u8; 20];
        short[..4].copy_from_slice(&0x6767_6d6c_u32.to_le_bytes());
        assert!(HeaderVocab::parse(&short).is_none(), "truncated header");
    }

    #[test]
    fn header_parse_should_reject_zero_dimensions() {
        assert!(HeaderVocab::parse(&synthetic_header(0, 1024, 24, 1024, 24, 80, 1)).is_none());
    }

    #[test]
    fn header_parse_should_read_real_medium_dimensions() {
        let kv = HeaderVocab::parse(&synthetic_header(51864, 1024, 24, 1024, 24, 80, 1))
            .expect("synthetic medium header should parse");
        assert_eq!((kv.audio_state, kv.audio_layer, kv.text_layer, kv.ftype), (1024, 24, 24, 1));
    }

    /// Peak memory must rise with model size, or the capability gate would
    /// happily enable large-v3 on a machine that cannot hold it.
    #[test]
    fn requirements_should_grow_with_the_model() {
        let tiny = ModelRequirements::from_header(
            &synthetic_header(51865, 384, 4, 384, 4, 80, 1),
            74 * 1_048_576,
        );
        let medium = ModelRequirements::from_header(
            &synthetic_header(51864, 1024, 24, 1024, 24, 80, 1),
            1463 * 1_048_576,
        );
        let large = ModelRequirements::from_header(
            &synthetic_header(51866, 1280, 32, 1280, 32, 128, 1),
            2952 * 1_048_576,
        );
        let peak = |r: ModelRequirements| r.peak_bytes.expect("header parses");
        assert!(peak(tiny) < peak(medium));
        assert!(peak(medium) < peak(large));
        assert!(large.is_recognised());
    }

    /// `large-v3` is the case that OOM'd on a 7.6 GB box. Its peak must exceed
    /// the file size, since weights alone are not the whole allocation.
    #[test]
    fn peak_should_exceed_file_size_for_a_real_model() {
        let file_bytes = 2952 * 1_048_576_u64;
        let peak = ModelRequirements::from_header(
            &synthetic_header(51866, 1280, 32, 1280, 32, 128, 1),
            file_bytes,
        )
        .peak_bytes
        .expect("header parses");
        assert!(peak > file_bytes, "peak {peak} must exceed weights {file_bytes}");
        assert!(peak < file_bytes * 2, "peak {peak} should stay within 2x weights");
    }

    #[test]
    fn unrecognised_file_should_report_no_peak() {
        let req = ModelRequirements::from_header(b"garbage", 1024);
        assert!(!req.is_recognised());
        assert_eq!(req.file_bytes, 1024);
    }

    /// Builds a ggml header with the given hparams for tests.
    fn synthetic_header(
        n_vocab: i32,
        audio_state: i32,
        audio_layer: i32,
        text_state: i32,
        text_layer: i32,
        n_mels: i32,
        ftype: i32,
    ) -> Vec<u8> {
        let values = [
            n_vocab, 1500, audio_state, audio_state / 64, audio_layer, 448, text_state,
            text_state / 64, text_layer, n_mels, ftype,
        ];
        let mut header = 0x6767_6d6c_u32.to_le_bytes().to_vec();
        for value in values {
            header.extend_from_slice(&value.to_le_bytes());
        }
        header
    }

    /// The capability gate is what lets a 64 GB machine use `large-v3` while a
    /// 4 GB laptop is told why it cannot. Thresholds are tested against real
    /// model peaks, decoupled from the host's live free memory.
    #[test]
    fn capability_should_refuse_a_model_larger_than_free_memory() {
        let medium = peak_for("ggml-medium.en.bin");
        assert_eq!(
            capability_from_peak(medium, 2 * 1024 * 1_048_576_u64),
            ModelCapability::InsufficientMemory
        );
        assert_eq!(
            capability_from_peak(medium, 8 * 1024 * 1_048_576_u64),
            ModelCapability::Ok
        );
    }

    /// The reserve must be the only margin. An earlier gate also demanded 50% slack
    /// *on top of* `peak + reserve`, so `medium` needed 2.7 GB of the 4 GB a
    /// single-margin gate asks for. With one absolute margin the requirement is
    /// `peak + reserve` and nothing more.
    #[test]
    fn capability_should_apply_only_the_reserve_margin() {
        let medium = peak_for("ggml-medium.en.bin");
        let exactly_enough = medium + MEMORY_RESERVE_BYTES + TIGHT_SLACK_BYTES;
        assert_eq!(
            capability_from_peak(medium, exactly_enough),
            ModelCapability::Ok,
            "peak + reserve + tight-slack must be sufficient"
        );
        // One byte less than that is not enough, and the shortfall is the single
        // reserve — no second, multiplicative margin.
        assert_eq!(
            capability_from_peak(medium, exactly_enough - 1),
            ModelCapability::Tight
        );
    }

    /// Freeing a little memory must flip a near-miss model to usable. `small` has
    /// an 803 MB peak, so it needs 1571 MB; a machine reporting just under that
    /// is refused, and just over it is allowed.
    #[test]
    fn capability_should_flip_at_the_reserve_boundary() {
        let small = peak_for("ggml-small.en.bin");
        let needed = small + MEMORY_RESERVE_BYTES;
        assert_eq!(
            capability_from_peak(small, needed - 1),
            ModelCapability::InsufficientMemory
        );
        assert_ne!(
            capability_from_peak(small, needed + TIGHT_SLACK_BYTES),
            ModelCapability::InsufficientMemory
        );
    }

    #[test]
    fn capability_should_flag_tight_memory_between_ok_and_refused() {
        let medium = peak_for("ggml-medium.en.bin");
        let needed = medium + MEMORY_RESERVE_BYTES;
        // Clears the reserve but leaves under TIGHT_SLACK_BYTES of headroom.
        assert_eq!(
            capability_from_peak(medium, needed + TIGHT_SLACK_BYTES / 2),
            ModelCapability::Tight
        );
        assert_eq!(
            capability_from_peak(medium, needed + TIGHT_SLACK_BYTES),
            ModelCapability::Ok
        );
    }

    /// Sub-gigabyte requirements must be quoted in MB. Reporting a 343 MB model
    /// as needing "0 GB" reads as nonsense to the user.
    #[test]
    fn memory_formatting_should_switch_units_at_one_gigabyte() {
        assert_eq!(format_memory(343), "343 MB");
        assert_eq!(format_memory(1023), "1023 MB");
        assert_eq!(format_memory(1024), "1.0 GB");
        assert_eq!(format_memory(3726), "3.6 GB");
    }

    #[test]
    fn capability_hint_should_quote_real_figures() {
        let hint = capability_hint(
            ModelCapability::Tight,
            Some(343),
            1544,
            "auto",
        )
        .expect("tight must explain itself");
        assert!(hint.contains("343 MB"), "must name the real requirement: {hint}");
        assert!(!hint.contains("0 GB"), "must not round 343 MB to 0 GB: {hint}");
    }

    #[test]
    fn capability_should_report_not_downloaded_when_file_absent() {
        assert_eq!(
            model_capability("ggml-nonexistent-model.bin", u64::MAX),
            ModelCapability::NotDownloaded
        );
    }

    /// An unreadable memory figure must not lock the user out of every model —
    /// the safe default is to allow, since the runtime OOM check is the backstop.
    #[test]
    fn capability_should_permit_when_memory_is_unknown() {
        assert_eq!(capability_from_peak(peak_for("ggml-base.en.bin"), u64::MAX), ModelCapability::Ok);
    }

    /// A refusal must name the way out, and CPU is only that way when the user
    /// has not already forced CPU.
    #[test]
    fn capability_hint_should_name_the_fix_and_respect_forced_cpu() {
        assert!(capability_hint(ModelCapability::Ok, Some(3727), 8192, "auto").is_none());
        let auto = capability_hint(ModelCapability::InsufficientMemory, Some(3727), 2048, "auto")
            .expect("a refusal must explain itself");
        assert!(auto.contains("CPU"), "should suggest CPU: {auto}");
        let forced = capability_hint(ModelCapability::InsufficientMemory, Some(3727), 2048, "cpu")
            .expect("a refusal must explain itself");
        assert!(!forced.contains("CPU"), "already on CPU: {forced}");
    }

    /// Peak memory for a real model file, decoupled from the host's live free
    /// memory (which varies with whatever else is running).
    fn peak_for(model: &str) -> u64 {
        model_requirements(&find_whisper_model_path_for_file(model))
            .peak_bytes
            .unwrap_or_else(|| panic!("{model} should resolve via find_whisper_model_path_for_file"))
    }

    /// The OOM signature is unambiguous, and misreading it matters: a generic
    /// failure would tell the user to retry, when the only fix is a smaller
    /// model or CPU.
    #[test]
    fn oom_detection_should_match_the_real_llama_cpp_failure() {
        let real = "ggml_vulkan: vk::Device::allocateMemory: ErrorOutOfDeviceMemory\n\
                    alloc_tensor_range: failed to allocate Vulkan0 buffer of size 1072015360\n\
                    GGML_ASSERT(buffer) failed";
        assert!(is_out_of_memory_failure(real));
    }

    #[test]
    fn oom_detection_should_not_match_unrelated_failures() {
        assert!(!is_out_of_memory_failure(""));
        assert!(!is_out_of_memory_failure("whisper_model_load: loading model"));
        // GGML_ASSERT alone also fires on internal bugs, so it must not be
        // treated as out-of-memory on its own.
        assert!(!is_out_of_memory_failure("GGML_ASSERT(buffer) failed"));
        assert!(!is_out_of_memory_failure("whisper-cli timed out after 30s"));
    }

    /// A cache hit must restore the same mode the probe recorded. This is the
    /// regression test for a bug where the fp32 workaround was dropped on every
    /// launch after the first, silently returning to the miscomputing kernels.
    #[test]
    fn seeding_from_cache_should_restore_the_recorded_mode() {
        seed_gpu_mode_from_cache(GpuProbeMode::GpuF32);
        assert_eq!(probed_gpu_mode(), GpuProbeMode::GpuF32);
        record_gpu_mode(GpuProbeMode::GpuF16);
        assert_eq!(probed_gpu_mode(), GpuProbeMode::GpuF16);
        record_gpu_mode(GpuProbeMode::GpuF32);
    }

    #[test]
    fn gpu_probe_mode_should_round_trip_through_its_encoding() {
        for mode in [GpuProbeMode::Cpu, GpuProbeMode::GpuF16, GpuProbeMode::GpuF32] {
            assert_eq!(GpuProbeMode::from_u8(mode.as_u8()), mode);
        }
    }

    /// Every mode must be distinguishable: a collision would make fp32 resolve
    /// to fp16 and reintroduce the corruption the ladder exists to prevent.
    #[test]
    fn gpu_probe_mode_encodings_should_be_distinct() {
        let encoded = [
            GpuProbeMode::Cpu.as_u8(),
            GpuProbeMode::GpuF16.as_u8(),
            GpuProbeMode::GpuF32.as_u8(),
        ];
        let mut sorted = encoded.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), encoded.len(), "mode encodings must be unique");
    }
    #[test] fn stderr_has_vulkan_backend_should_detect_gpu_usage() { let gpu = "whisper_backend_init_gpu: using Vulkan0 backend\nwhisper_print_timings: total time = 3.0s\n"; assert!(stderr_has_vulkan_backend(gpu)); let cpu = "whisper_backend_init_cpu: using CPU backend\nwhisper_print_timings: total time = 130.0s\n"; assert!(!stderr_has_vulkan_backend(cpu)); let empty = ""; assert!(!stderr_has_vulkan_backend(empty)); }
    #[test] fn wait_timeout_should_detect_and_kill_hung_child() { let mut child = std::process::Command::new("ping").arg("-n").arg("31").arg("127.0.0.1").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().expect("spawn ping sleep"); let started = std::time::Instant::now(); let waited = child.wait_timeout(Duration::from_secs(2)).unwrap(); assert!(waited.is_none(), "ping child should not exit in 2s"); child.kill().unwrap(); child.wait().unwrap(); assert!(started.elapsed() < Duration::from_secs(5), "kill should be prompt, took {:?}", started.elapsed()); }
    #[test] fn is_allowed_model_should_allow_listed_and_reject_other() {
        assert!(is_allowed_model("ggml-base.en.bin"));
        assert!(is_allowed_model("ggml-large-v3-turbo.bin"));
        assert!(!is_allowed_model("../etc/passwd"));
        assert!(!is_allowed_model("ggml-base.en.bin; rm -rf /"));
    }
    /// A measurement must be rejected unless it matches the whisper build and the
/// calibration logic, or a stale or bogus figure silently mis-sizes every
/// subsequent timeout.
#[test]
fn calibration_should_only_be_usable_when_version_and_rev_match() {
    let good = crate::settings::HostCalibration {
        cost_rate: 0.4,
        whisper_version: "1.9.3-dev".into(),
        calibration_rev: CALIBRATION_REV,
        probe_audio_secs: 6.5,
    };
    assert!(good.is_usable("1.9.3-dev", CALIBRATION_REV));
    // A whisper upgrade invalidates it.
    assert!(!good.is_usable("1.9.4", CALIBRATION_REV));
    // A logic bump invalidates it.
    assert!(!good.is_usable("1.9.3-dev", CALIBRATION_REV + 1));
    // A default (never measured) is never usable.
    let unset = crate::settings::HostCalibration::default();
    assert!(!unset.is_usable("1.9.3-dev", CALIBRATION_REV));
    // An unknown version cannot be calibrated against.
    assert!(!good.is_usable("unknown", CALIBRATION_REV));
}

/// Zero and negative measurements must be refused outright — a zero scale would
/// collapse every budget to the 30s floor and kill large models again.
#[test]
fn calibration_should_reject_non_positive_measurements() {
    for rate in [0.0_f64, -1.0] {
        let bad = crate::settings::HostCalibration {
            cost_rate: rate,
            whisper_version: "1.9.3-dev".into(),
            calibration_rev: CALIBRATION_REV,
            probe_audio_secs: 6.5,
        };
        assert!(!bad.is_usable("1.9.3-dev", CALIBRATION_REV));
    }
}

/// Without a measurement the fallback constant applies; a measurement replaces
/// it. Tested on the pure chooser, since the process-global slot is filled once
/// and cannot be reset between parallel tests.
#[test]
fn measured_units_should_replace_the_fallback_constant() {
    assert_eq!(cost_rate_for(None), COST_RATE_PER_UNIT);
    assert_eq!(cost_rate_for(Some(0.25)), 0.25);
    // A nonsensical measurement must not silently zero every budget.
    assert_eq!(cost_rate_for(Some(0.0)), COST_RATE_PER_UNIT);
    assert_eq!(cost_rate_for(Some(-2.0)), COST_RATE_PER_UNIT);
    assert_eq!(cost_rate_for(Some(f64::NAN)), COST_RATE_PER_UNIT);
    assert_eq!(cost_rate_for(Some(f64::INFINITY)), COST_RATE_PER_UNIT);
}

/// The whole point of calibrating: a faster host must get a tighter budget, a
/// slower one a looser budget. The scale is measured as `units / elapsed`, so it
/// rises with speed and the budget must therefore divide by it.
#[test]
fn calibration_should_rescale_timeout_budgets() {
    let m = "ggml-medium.bin";
    let clip = 7.5;
    let budget_with = |rate: f64| {
        (clip * model_cost_units(m) * cost_rate_for(Some(rate)) * TIMEOUT_SAFETY_FACTOR).max(30.0)
    };

    let baseline = budget_with(f64::from(COST_RATE_PER_UNIT));
    // The fallback rate came from this machine, so it must clear the work
    // actually measured here.
    assert!(baseline >= 131.0, "baseline {baseline} must clear the measured 131s");

    // Twice as fast -> half the rate -> half the budget.
    let faster = budget_with(f64::from(COST_RATE_PER_UNIT) / 2.0);
    assert!((faster - baseline / 2.0).abs() < 1.0, "{faster} should be half of {baseline}");

    // Half as fast -> double the rate -> double the budget.
    let slower = budget_with(f64::from(COST_RATE_PER_UNIT) * 2.0);
    assert!((slower - baseline * 2.0).abs() < 1.0, "{slower} should be double of {baseline}");
    assert!(faster < baseline && baseline < slower, "faster < baseline < slower");
}

/// A 10x faster host must not be told to wait 10x longer. This is the inversion
/// bug that motivated the divisor, pinned so it cannot come back.
#[test]
fn a_faster_host_must_never_get_a_larger_budget() {
    let m = "ggml-medium.bin";
    let clip = 7.5;
    let budget_with = |rate: f64| {
        (clip * model_cost_units(m) * cost_rate_for(Some(rate)) * TIMEOUT_SAFETY_FACTOR).max(30.0)
    };
    let reference = budget_with(f64::from(COST_RATE_PER_UNIT));
    for factor in [2.0_f64, 5.0, 10.0, 50.0] {
        // A faster host measures a proportionally smaller rate.
        let faster = budget_with(f64::from(COST_RATE_PER_UNIT) / factor);
        assert!(
            faster < reference,
            "a {factor}x faster host must get a tighter budget, got {faster} vs {reference}"
        );
    }
}

    #[test] fn list_available_models_should_return_12_with_download_status() {
        let models = list_available_models();
        assert_eq!(models.len(), 12);
        let base_en = models.iter().find(|m| m.file == "ggml-base.en.bin").expect("base.en in list");
        assert!(base_en.is_downloaded, "base.en should be downloaded in this repo");
    }
    #[test] #[ignore] fn transcribe_via_cli_should_transcribe_sample_wav() { let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/test"); let speech = test_dir.join("speech_test.wav"); if !speech.exists() { eprintln!("SKIP: speech_test.wav missing"); return; }         let samples = load_test_wav_16k(&speech).expect("load speech_test.wav");
        let t0 = std::time::Instant::now();
        let text = transcribe_via_cli(&samples, "ggml-base.en.bin", None, None, true, GpuProbeMode::GpuF16).expect("transcribe_via_cli").0; let elapsed = t0.elapsed().as_secs_f32(); println!("transcribe_via_cli: {elapsed:.2}s -> \"{text}\""); assert!(!text.trim().is_empty(), "transcript must not be empty"); assert!(!text.contains('['), "bracket non-speech tags should be stripped: {text}"); assert!(elapsed < 15.0, "too slow for Vulkan path: {elapsed:.2}s"); }
    #[test] #[ignore] fn transcribe_via_cli_should_return_empty_for_noise() { let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/test"); for name in ["noise_loud.wav", "noise_crackle.wav", "silence.wav"] { let p = test_dir.join(name); if !p.exists() { eprintln!("SKIP: {name} missing"); continue; }             let samples = load_test_wav_16k(&p).expect("load noise sample");
            let text = transcribe_via_cli(&samples, "ggml-base.en.bin", None, None, true, GpuProbeMode::GpuF16).expect("transcribe_via_cli").0; println!("{name}: -> \"{text}\""); assert!(text.trim().is_empty(), "{name} should yield empty transcript, got \"{text}\""); } }
}
