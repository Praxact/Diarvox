//! Whether a model can run on this machine right now.
//!
//! Compares a model's peak requirement (from [`super::model_spec`]) against
//! *available* physical memory. Both CPU and GPU draw from the same pool on UMA
//! parts, and dedicated VRAM is still backed by system memory, so one check
//! covers either device.
//!
//! This is a pre-flight check. The backstop is [`is_out_of_memory_failure`],
//! which catches a refusal the memory estimate did not predict.

use super::{find_whisper_model_path_for_file, model_requirements};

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
pub(super) const MEMORY_RESERVE_BYTES: u64 = 768 * 1_048_576;

/// Free memory left over after the reserve at which the verdict is "tight" rather
/// than fine: enough headroom to load, not enough to be comfortable.
pub(super) const TIGHT_SLACK_BYTES: u64 = 512 * 1_048_576;

/// Verdict for a known peak and a given amount of free memory.
///
/// Split out from [`model_capability`] so the thresholds can be tested against
/// real model files without depending on whatever else is running on the host.
pub(super) fn capability_from_peak(peak_bytes: u64, available_bytes: u64) -> ModelCapability {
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
pub(super) fn format_memory(mb: u64) -> String {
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
