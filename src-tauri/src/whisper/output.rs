//! Turning whisper-cli output into text, and speech into a file it can read.
//!
//! Two items here are `pub(super)` because sibling modules reach them:
//! `unique_temp_path` (staging for calibration and the driver) and
//! `stderr_has_vulkan_backend` (the driver checks it to confirm a GPU actually
//! engaged rather than silently falling back to CPU).
//!
//! Pure functions: parse stdout/stderr, stage temp WAVs, size the time budget.
//! Nothing here spawns a process, so the parsing rules are testable alone.
//!
use anyhow::{Context, Result};
use std::path::PathBuf;

use std::sync::atomic::Ordering;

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
        writer
            .write_sample(v)
            .context("failed to write temp WAV sample")?;
    }
    writer.finalize().context("failed to finalize temp WAV")?;
    Ok(path)
}

/// Builds a unique temp file path. Uniqueness matters so a slow-to-exit
/// whisper-cli from utterance N cannot collide with utterance N+1's file.
pub(super) fn unique_temp_path(ext: &str) -> PathBuf {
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
pub(super) fn stderr_has_vulkan_backend(stderr: &str) -> bool {
    stderr.contains("Vulkan0 backend") || stderr.contains("ggml_vulkan")
}

/// True when the Vulkan backend is backed by a CPU implementation. Mesa's
/// `llvmpipe` and devices reported as `PHYSICAL_DEVICE_TYPE_CPU` can initialise
/// a Vulkan backend and produce correct output, but they are software
/// rendering, not hardware acceleration.
pub(super) fn stderr_indicates_software_gpu(stderr: &str) -> bool {
    stderr.to_ascii_lowercase().contains("llvmpipe") || stderr.contains("PHYSICAL_DEVICE_TYPE_CPU")
}

/// True only when stderr confirms a Vulkan backend that is not software-backed.
pub(super) fn gpu_backend_confirmed(stderr: &str) -> bool {
    stderr_has_vulkan_backend(stderr) && !stderr_indicates_software_gpu(stderr)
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
pub(crate) fn parse_whisper_output(stdout: &str, stderr: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_timestamp_prefix_should_remove_timestamp_and_keep_text() {
        assert_eq!(
            strip_timestamp_prefix("[00:00:00.000 --> 00:00:03.600]   Hello world."),
            "Hello world."
        );
        assert_eq!(
            strip_timestamp_prefix("No timestamp line"),
            "No timestamp line"
        );
    }

    #[test]
    fn parse_whisper_output_should_join_timestamped_segments() {
        let out = "[00:00:00.000 --> 00:00:03.600]   Hello world.\n[00:00:03.600 --> 00:00:06.600]   Second sentence.\n";
        assert_eq!(
            parse_whisper_output(out, ""),
            "Hello world. Second sentence."
        );
    }

    #[test]
    fn parse_whisper_output_should_ignore_log_lines() {
        let out = "whisper_print_timings: load time = 500 ms\n[00:00:00.000 --> 00:00:01.000]   Only speech\n";
        assert_eq!(parse_whisper_output(out, ""), "Only speech");
    }

    #[test]
    fn parse_whisper_output_should_return_empty_for_pure_nonspeech_tag() {
        assert_eq!(
            parse_whisper_output("[00:00:00.000 --> 00:00:10.000]   [BLANK_AUDIO]\n", ""),
            ""
        );
        assert_eq!(
            parse_whisper_output("[00:00:00.000 --> 00:00:10.000]   [Music]\n", ""),
            ""
        );
        assert_eq!(
            parse_whisper_output("[00:00:00.000 --> 00:00:02.920]   (clipper buzzing)\n", ""),
            ""
        );
        assert_eq!(
            parse_whisper_output("[00:00:00.000 --> 00:00:02.740]   (water splashing)\n", ""),
            ""
        );
    }

    #[test]
    fn parse_whisper_output_should_keep_tag_embedded_in_speech() {
        assert_eq!(
            parse_whisper_output(
                "[00:00:00.000 --> 00:00:05.000]   Hello [inaudible] world\n",
                ""
            ),
            "Hello [inaudible] world"
        );
        assert_eq!(
            parse_whisper_output(
                "[00:00:00.000 --> 00:00:05.000]   Hello (coughing) world\n",
                ""
            ),
            "Hello (coughing) world"
        );
    }

    #[test]
    fn is_pure_nonspeech_marker_should_match_both_bracket_styles() {
        assert!(is_pure_nonspeech_marker("[Music]"));
        assert!(is_pure_nonspeech_marker("[BLANK_AUDIO]"));
        assert!(is_pure_nonspeech_marker("(clipper buzzing)"));
        assert!(is_pure_nonspeech_marker("(water splashing)"));
        assert!(!is_pure_nonspeech_marker("Hello [inaudible] world"));
        assert!(!is_pure_nonspeech_marker("Hello (coughing) world"));
        assert!(!is_pure_nonspeech_marker("Hello world."));
        assert!(!is_pure_nonspeech_marker("[Music] then hello"));
        assert!(!is_pure_nonspeech_marker("hello (coughing)"));
        assert!(!is_pure_nonspeech_marker("(coughing) hello (sneezing)"));
        assert!(!is_pure_nonspeech_marker("[Music] (coughing)"));
    }

    #[test]
    fn parse_whisper_output_should_keep_two_paren_spans_with_speech_between() {
        let out = "[00:00:00.000 --> 00:00:05.000]   (coughing) hello (sneezing)\n";
        assert_eq!(parse_whisper_output(out, ""), "(coughing) hello (sneezing)");
    }

    #[test]
    fn parse_whisper_output_should_fallback_to_stderr_when_stdout_empty() {
        let out = "";
        let err = "whisper_print_timings: total time = 3.0s\n[00:00:00.000 --> 00:00:02.000]   From stderr\n";
        assert_eq!(parse_whisper_output(out, err), "From stderr");
    }

    #[test]
    fn stderr_has_vulkan_backend_should_detect_gpu_usage() {
        let gpu = "whisper_backend_init_gpu: using Vulkan0 backend\nwhisper_print_timings: total time = 3.0s\n";
        assert!(stderr_has_vulkan_backend(gpu));
        let cpu = "whisper_backend_init_cpu: using CPU backend\nwhisper_print_timings: total time = 130.0s\n";
        assert!(!stderr_has_vulkan_backend(cpu));
        let empty = "";
        assert!(!stderr_has_vulkan_backend(empty));
    }

    #[test]
    fn gpu_backend_confirmed_should_accept_hardware_vulkan() {
        let stderr =
            "whisper_backend_init_gpu: using Vulkan0 backend\nggml_vulkan: Found 1 Vulkan devices\n";
        assert!(gpu_backend_confirmed(stderr));
    }

    #[test]
    fn gpu_backend_confirmed_should_reject_cpu_fallback_and_empty_stderr() {
        let cpu = "whisper_backend_init_cpu: using CPU backend\nwhisper_print_timings: total time = 130.0s\n";
        assert!(!gpu_backend_confirmed(cpu));
        assert!(!gpu_backend_confirmed(""));
    }

    #[test]
    fn gpu_backend_confirmed_should_reject_llvmpipe() {
        let stderr = "ggml_vulkan: 0 = LLVMpipe (LLVM 17.0.6, 256 bits) (API: Vulkan)\n";
        assert!(!gpu_backend_confirmed(stderr));
    }

    #[test]
    fn gpu_backend_confirmed_should_reject_cpu_device_type() {
        let stderr =
            "whisper_backend_init_gpu: using Vulkan0 backend\nggml_vulkan: Device 0: type PHYSICAL_DEVICE_TYPE_CPU\n";
        assert!(!gpu_backend_confirmed(stderr));
    }
}
