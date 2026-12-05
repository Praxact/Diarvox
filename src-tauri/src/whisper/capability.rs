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
#[cfg(windows)]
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

/// Linux reads the kernel's own available-memory estimate. A missing or
/// malformed file means no gate, matching the Windows failure behavior.
#[cfg(target_os = "linux")]
pub(crate) fn available_memory_bytes() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|contents| parse_mem_available(&contents))
        .unwrap_or(u64::MAX)
}

/// Parses `MemAvailable` from `/proc/meminfo`, returned in bytes.
#[cfg(any(target_os = "linux", test))]
fn parse_mem_available(contents: &str) -> Option<u64> {
    let line = contents
        .lines()
        .find(|line| line.starts_with("MemAvailable:"))?;
    let kib = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    Some(kib.saturating_mul(1024))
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
/// run. `required_mb` is the model's peak; the displayed figure adds the reserve.
/// The wording names the actual shortfall rather than a generic failure, and
/// points at the setting when CPU is the way out.
pub(crate) fn capability_hint(
    capability: ModelCapability,
    required_mb: Option<u64>,
    available_mb: u64,
    compute: &str,
) -> Option<String> {
    let reserve_mb = MEMORY_RESERVE_BYTES / 1_048_576;
    let required_with_reserve_mb = required_mb.unwrap_or(0).saturating_add(reserve_mb);
    let required = format_memory(required_with_reserve_mb);
    let reserve = format_memory(reserve_mb);
    let available = format_memory(available_mb);
    // One decimal can render a real shortfall as "1.1 GB needed; 1.1 GB
    // available". Call that out when the gap is small enough to be confusing.
    let shortfall = if capability == ModelCapability::InsufficientMemory
        && required_with_reserve_mb > available_mb
        && required_with_reserve_mb - available_mb < 128
    {
        " — just short"
    } else {
        ""
    };
    match capability {
        ModelCapability::Ok => None,
        ModelCapability::Tight => Some(format!(
            "Needs {required} free (including a {reserve} reserve); {available} available{shortfall}. \
             Close other apps first, or pick a smaller model."
        )),
        ModelCapability::InsufficientMemory => Some(format!(
            "Needs {required} free (including a {reserve} reserve); {available} available{shortfall}. {}",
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

#[cfg(test)]
mod tests {
    use super::super::model_spec::ModelRequirements;
    use super::super::testutil::synthetic_header;
    use super::*;

    /// Medium-shaped synthetic model (~1.5 GB of weights).
    fn medium_peak() -> u64 {
        synthetic_peak(51864, 1024, 24, 1463)
    }

    /// Small-shaped synthetic model (~466 MB of weights).
    fn small_peak() -> u64 {
        synthetic_peak(51865, 768, 12, 466)
    }

    /// Base-shaped synthetic model (~142 MB of weights).
    fn base_peak() -> u64 {
        synthetic_peak(51864, 512, 6, 142)
    }

    /// Peak bytes for a synthetic whisper model header. The capability tests
    /// only need a realistic figure; reading real weights made them fail on any
    /// checkout where `models/` had not been downloaded.
    fn synthetic_peak(n_vocab: i32, state: i32, layers: i32, file_mb: u64) -> u64 {
        ModelRequirements::from_header(
            &synthetic_header(n_vocab, state, layers, state, layers, 80, 1),
            file_mb * 1_048_576,
        )
        .peak_bytes
        .expect("synthetic header should parse")
    }

    #[test]
    fn capability_should_refuse_a_model_larger_than_free_memory() {
        let medium = medium_peak();
        assert_eq!(
            capability_from_peak(medium, 2 * 1024 * 1_048_576_u64),
            ModelCapability::InsufficientMemory
        );
        assert_eq!(
            capability_from_peak(medium, 8 * 1024 * 1_048_576_u64),
            ModelCapability::Ok
        );
    }

    #[test]
    fn capability_should_apply_only_the_reserve_margin() {
        let medium = medium_peak();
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

    #[test]
    fn capability_should_flip_at_the_reserve_boundary() {
        let small = small_peak();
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
        let medium = medium_peak();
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

    #[test]
    fn proc_meminfo_should_return_mem_available_in_bytes() {
        let fixture = "MemTotal:       16316344 kB\n\
                       MemFree:         1889912 kB\n\
                       MemAvailable:    7582836 kB\n\
                       Buffers:          229176 kB\n";

        assert_eq!(parse_mem_available(fixture), Some(7_582_836 * 1024));
    }

    #[test]
    fn proc_meminfo_should_return_none_without_mem_available() {
        let fixture = "MemTotal:       16316344 kB\nMemFree:  1889912 kB\n";

        assert_eq!(parse_mem_available(fixture), None);
    }

    #[test]
    fn memory_formatting_should_switch_units_at_one_gigabyte() {
        assert_eq!(format_memory(343), "343 MB");
        assert_eq!(format_memory(1023), "1023 MB");
        assert_eq!(format_memory(1024), "1.0 GB");
        assert_eq!(format_memory(3726), "3.6 GB");
    }

    #[test]
    fn capability_hint_should_name_the_fix_and_respect_forced_cpu() {
        assert!(capability_hint(ModelCapability::Ok, Some(3727), 8192, "auto").is_none());
        let auto = capability_hint(
            ModelCapability::InsufficientMemory,
            Some(3727),
            2048,
            "auto",
        )
        .expect("a refusal must explain itself");
        assert!(auto.contains("CPU"), "should suggest CPU: {auto}");
        let forced = capability_hint(ModelCapability::InsufficientMemory, Some(3727), 2048, "cpu")
            .expect("a refusal must explain itself");
        assert!(!forced.contains("CPU"), "already on CPU: {forced}");
    }

    #[test]
    fn capability_hint_should_quote_real_figures() {
        let hint = capability_hint(ModelCapability::Tight, Some(343), 1544, "auto")
            .expect("tight must explain itself");
        assert!(
            hint.contains("1.1 GB"),
            "must include the reserve in the requirement: {hint}"
        );
        assert!(hint.contains("768 MB"), "must name the reserve: {hint}");
        assert!(
            !hint.contains("343 MB"),
            "must not present the model peak as the total need: {hint}"
        );
        assert!(
            !hint.contains("0 GB"),
            "must not round a sub-gigabyte figure to 0 GB: {hint}"
        );
    }

    #[test]
    fn capability_hint_should_call_out_a_rounding_shortfall() {
        let hint = capability_hint(ModelCapability::InsufficientMemory, Some(343), 1100, "auto")
            .expect("a refusal must explain itself");
        assert!(
            hint.contains("1.1 GB"),
            "both figures round to 1.1 GB: {hint}"
        );
        assert!(
            hint.contains("just short"),
            "must distinguish a near miss from a large shortfall: {hint}"
        );

        let far = capability_hint(
            ModelCapability::InsufficientMemory,
            Some(3727),
            2048,
            "auto",
        )
        .expect("a refusal must explain itself");
        assert!(
            !far.contains("just short"),
            "a clear shortfall must not be softened: {far}"
        );
    }

    #[test]
    fn capability_should_report_not_downloaded_when_file_absent() {
        assert_eq!(
            model_capability("ggml-nonexistent-model.bin", u64::MAX),
            ModelCapability::NotDownloaded
        );
    }

    #[test]
    fn capability_should_permit_when_memory_is_unknown() {
        assert_eq!(
            capability_from_peak(base_peak(), u64::MAX),
            ModelCapability::Ok
        );
    }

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
        assert!(!is_out_of_memory_failure(
            "whisper_model_load: loading model"
        ));
        // GGML_ASSERT alone also fires on internal bugs, so it must not be
        // treated as out-of-memory on its own.
        assert!(!is_out_of_memory_failure("GGML_ASSERT(buffer) failed"));
        assert!(!is_out_of_memory_failure("whisper-cli timed out after 30s"));
    }
}
