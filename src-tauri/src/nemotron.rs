//! Nemotron-3 speaker diarization sidecar — spec: workspace speaker labels.
//!
//! Mirrors the `whisper-cli` integration: Windows x64 and Linux x86_64 ship
//! vendored native sidecars (`vendor/nemo/nemo-speech.exe` and
//! `vendor/nemo-linux/bin/nemo-speech`) spawned per job with file-redirected
//! output, a clip-scaled hang-safety timeout, and plain-language errors.
//! Unsupported targets report speaker labeling unavailable.
//!
//! Diarization always runs whole-file (never per Whisper chunk): speaker
//! channels are arrival-ordered, so chunking would reset identities
//! mid-meeting. Callers add Whisper chunk offsets to segments themselves.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use wait_timeout::ChildExt;

use crate::temp_guard::remove_on_drop;
use crate::whisper;

/// GGUF weights filename for the vendored diarization model.
pub(crate) const NEMO_MODEL_FILE: &str = "Nemotron-3-Diarization.q8_0.gguf";

/// User-facing reason labels are unavailable until the model is downloaded.
pub(crate) const MODEL_MISSING_ERROR: &str =
    "Download the speaker-labeling model in Models to enable speaker labels.";

/// Vendor directory for the current target's diarization payload.
#[cfg(target_os = "linux")]
const NEMO_VENDOR_DIR: &str = "vendor/nemo-linux";
#[cfg(not(target_os = "linux"))]
const NEMO_VENDOR_DIR: &str = "vendor/nemo";

/// Error returned when this target has no native diarization sidecar.
pub(crate) const UNSUPPORTED_PLATFORM_ERROR: &str =
    "Speaker labeling is unavailable on this platform.";

/// Whether this build ships a native diarization sidecar. Windows x64 and
/// Linux x86_64 ship sidecars; other targets report speaker labeling as
/// unavailable.
pub(crate) fn diarization_supported() -> bool {
    cfg!(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))
}

/// Frontend gate for speaker labels: platform support, timestamped
/// transcription for the active provider/model, and downloaded weights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SpeakerLabelAvailability {
    pub ready: bool,
    pub reason: Option<String>,
}

pub(crate) fn speaker_label_availability(provider: &str, model: &str) -> SpeakerLabelAvailability {
    speaker_label_availability_for(
        diarization_supported(),
        whisper::supports_segment_timestamps(provider, model),
        find_nemo_model_path().exists(),
    )
}

fn speaker_label_availability_for(
    platform_supported: bool,
    segments_supported: bool,
    model_downloaded: bool,
) -> SpeakerLabelAvailability {
    if !platform_supported {
        return unavailable(UNSUPPORTED_PLATFORM_ERROR);
    }
    if !segments_supported {
        return unavailable(whisper::SEGMENTS_REQUIRED_ERROR);
    }
    if !model_downloaded {
        return unavailable(MODEL_MISSING_ERROR);
    }
    SpeakerLabelAvailability {
        ready: true,
        reason: None,
    }
}

fn unavailable(reason: &str) -> SpeakerLabelAvailability {
    SpeakerLabelAvailability {
        ready: false,
        reason: Some(reason.to_string()),
    }
}

/// Platform-relative path to a vendored sidecar executable filename.
fn nemo_cli_relative_path(name: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        format!("{NEMO_VENDOR_DIR}/bin/{name}")
    }
    #[cfg(not(target_os = "linux"))]
    {
        format!("{NEMO_VENDOR_DIR}/{name}")
    }
}

/// One `nemo-speech diarize --format json` segment: speaker activity window.
/// Field names match the CLI JSON (`start`, `end`, `speaker`); speaker ids
/// are arrival-ordered (first voice in the audio is 1).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub(crate) struct SpeakerSegment {
    pub start: f32,
    pub end: f32,
    pub speaker: u32,
}

#[derive(Debug, Deserialize)]
struct NemoDiarizeOutput {
    #[serde(default)]
    segments: Vec<SpeakerSegment>,
}

/// Builds a unique temp path for CLI outputs. Uniqueness is pid + nanos +
/// a process-wide counter (Windows clock granularity is coarse, so nanos
/// alone can repeat). Never pre-create the `-o` target: nemo-speech refuses
/// to overwrite an existing output file.
fn nemo_unique_temp_path(ext: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "nemo_diar_{}_{}_{}.{}",
        std::process::id(),
        nanos,
        n,
        ext
    ))
}

/// Resolves the native nemo-speech binary at runtime. Order: installed resource
/// dir (set once from setup via [`whisper::set_resource_dir`]), Windows
/// exe-adjacent staging copy, then a repo walk-up from the exe to the platform
/// vendor path. Returns a path even if it doesn't exist — caller decides how
/// to report.
pub(crate) fn find_nemo_cli_path() -> PathBuf {
    let name = crate::platform::executable_name("nemo-speech");
    let relative = nemo_cli_relative_path(&name);
    if let Some(p) = whisper::resource_candidate(&relative) {
        return p;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            #[cfg(windows)]
            {
                let p = dir.join(&name);
                if p.exists() {
                    return p;
                }
            }
            // When exe is in `target/release` (or `target/release/deps` for tests),
            // walk up to the repo root and check the platform vendor path.
            for ancestor in dir.ancestors() {
                let candidate = ancestor.join(&relative);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from(name)
}

/// Resolves the diarization GGUF inside the one [`whisper::models_dir`], so
/// downloads and reads agree on a single location regardless of the CWD.
/// Returns a path even if the file doesn't exist — caller decides how to report.
pub(crate) fn find_nemo_model_path() -> PathBuf {
    whisper::models_dir().join(NEMO_MODEL_FILE)
}

/// Audio-length-scaled timeout for `nemo-speech diarize`, mirroring the
/// whisper hang-safety philosophy (`max(FLOOR, secs * MULT)`): measured ~1x
/// realtime on CPU plus model-load seconds, so 4x headroom is a safety net
/// against true hangs, not a performance budget.
fn nemo_timeout(audio_secs: f32) -> Duration {
    Duration::from_secs_f32((audio_secs * 4.0).max(60.0))
}

/// Diarizes one audio file (any supported input format) and returns
/// arrival-ordered speaker segments. The CLI only accepts `.wav`, so the
/// file is decoded to 16k mono and staged as a temp WAV first — the same
/// normalization the transcription path already performs.
/// Runs in the caller's blocking context; never call on an async executor
/// thread — the workspace wraps job work in `spawn_blocking` already.
pub(crate) fn diarize_file(path: &Path, audio_secs: f32) -> Result<Vec<SpeakerSegment>> {
    if !diarization_supported() {
        anyhow::bail!(UNSUPPORTED_PLATFORM_ERROR);
    }
    let cli = find_nemo_cli_path();
    if !cli.exists() {
        anyhow::bail!(
            "Speaker labeling unavailable: nemo-speech not found at {} — see {NEMO_VENDOR_DIR}/ in the repo or reinstall the app",
            cli.display()
        );
    }
    let model = find_nemo_model_path();
    if !model.exists() {
        anyhow::bail!(
            "Speaker labeling unavailable: diarization model not found: {} — download it on demand from Settings",
            model.display()
        );
    }

    let (samples, _) = crate::audio_decode::decode_to_16k_mono(path)?;
    let temp_wav = whisper::write_temp_wav_16k(&samples)?;
    let _guard_wav = remove_on_drop(temp_wav.clone());

    let temp_out = nemo_unique_temp_path("json");
    let _guard_out = remove_on_drop(temp_out.clone());
    let temp_err = temp_out.with_extension("err.txt");
    let _guard_err = remove_on_drop(temp_err.clone());

    let timeout = nemo_timeout(audio_secs);
    println!(
        "nemo-speech: spawning {} diarize {} (audio {:.1}s, timeout {:.0}s)",
        cli.display(),
        path.display(),
        audio_secs,
        timeout.as_secs_f32()
    );

    // The JSON arrives via the `-o` file, not stdout: stdout is discarded
    // and temp_out must NOT be pre-created (the CLI refuses to overwrite).
    let err_file = std::fs::File::create(&temp_err).with_context(|| {
        format!(
            "failed to create {} for stderr redirect",
            temp_err.display()
        )
    })?;

    let mut child = whisper::hidden_whisper_command(&cli)
        .arg("diarize")
        .arg(&temp_wav)
        .arg("--model")
        .arg(&model)
        .arg("--format")
        .arg("json")
        .arg("-o")
        .arg(&temp_out)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::from(err_file))
        .spawn()
        .with_context(|| format!("failed to spawn {}", cli.display()))?;

    let status = match child
        .wait_timeout(timeout)
        .context("failed to wait for nemo-speech")?
    {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!(
                "nemo-speech timed out after {:.0}s (audio {:.1}s) — killed",
                timeout.as_secs_f32(),
                audio_secs
            );
        }
    };
    if !status.success() {
        let err_tail = std::fs::read_to_string(&temp_err).unwrap_or_default();
        anyhow::bail!(
            "nemo-speech failed ({}): stderr tail {:?}",
            status,
            &err_tail[err_tail.len().saturating_sub(2000)..]
        );
    }

    let json =
        std::fs::read_to_string(&temp_out).context("failed to read nemo-speech JSON output")?;
    let parsed: NemoDiarizeOutput =
        serde_json::from_str(&json).context("failed to parse nemo-speech JSON output")?;
    Ok(parsed.segments)
}

/// Overlap length in seconds between two half-open windows.
fn overlap(a_start: f32, a_end: f32, b_start: f32, b_end: f32) -> f32 {
    (a_end.min(b_end) - a_start.max(b_start)).max(0.0)
}

/// Speaker with the largest overlap for one transcript segment; ties go to
/// the lowest arrival-ordered id. `None` when no diarization window overlaps.
pub(crate) fn best_speaker(
    segment: &whisper::WhisperSegment,
    speakers: &[SpeakerSegment],
) -> Option<u32> {
    speakers
        .iter()
        .map(|sp| {
            (
                overlap(segment.start_secs, segment.end_secs, sp.start, sp.end),
                sp.speaker,
            )
        })
        .filter(|(overlap, _)| *overlap > 0.0)
        .min_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.1.cmp(&b.1))
        })
        .map(|(_, speaker)| speaker)
}

/// Formats a speaker turn's start offset as `[mm:ss]`, or `[h:mm:ss]` once
/// the recording passes an hour. Fractional seconds are floored.
fn format_turn_timestamp(start_secs: f32) -> String {
    let total_secs = start_secs.max(0.0).floor() as u64;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Merges speaker labels onto timestamped transcript segments (already
/// chunk-offset by the caller). Each segment takes the speaker with the
/// largest overlap; ties go to the lowest speaker index (arrival order).
/// Segments with no speaker overlap stay plain. Consecutive same-speaker
/// segments are grouped into one `[mm:ss] Speaker N:` line stamped with the
/// turn's first transcript segment; empty diarization input returns the plain
/// space-joined transcript.
pub(crate) fn apply_speaker_labels(
    transcript: &[whisper::WhisperSegment],
    speakers: &[SpeakerSegment],
) -> String {
    if transcript.is_empty() {
        return String::new();
    }
    if speakers.is_empty() {
        return transcript
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
    }
    let mut out = String::new();
    let mut current_speaker: Option<u32> = None;
    for seg in transcript {
        let best = best_speaker(seg, speakers);
        match (best, current_speaker) {
            (Some(speaker), Some(current)) if speaker == current => {
                out.push(' ');
                out.push_str(&seg.text);
            }
            (Some(speaker), _) => {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!(
                    "[{}] Speaker {speaker}: {}",
                    format_turn_timestamp(seg.start_secs),
                    seg.text
                ));
                current_speaker = Some(speaker);
            }
            (None, _) => {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&seg.text);
                current_speaker = None;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::whisper::WhisperSegment;

    fn w(start: f32, end: f32, text: &str) -> WhisperSegment {
        WhisperSegment {
            start_secs: start,
            end_secs: end,
            text: text.to_string(),
        }
    }

    fn s(start: f32, end: f32, speaker: u32) -> SpeakerSegment {
        SpeakerSegment {
            start,
            end,
            speaker,
        }
    }

    #[test]
    fn speaker_label_availability_should_be_ready_when_all_requirements_are_met() {
        let availability = speaker_label_availability_for(true, true, true);

        assert!(availability.ready);
        assert_eq!(availability.reason, None);
    }

    #[test]
    fn speaker_label_availability_should_explain_unsupported_timestamped_transcription() {
        let availability = speaker_label_availability_for(true, false, true);

        assert!(!availability.ready);
        assert_eq!(
            availability.reason.as_deref(),
            Some(whisper::SEGMENTS_REQUIRED_ERROR)
        );
    }

    #[test]
    fn speaker_label_availability_should_explain_missing_model_after_capability_check() {
        let availability = speaker_label_availability_for(true, true, false);

        assert!(!availability.ready);
        assert_eq!(availability.reason.as_deref(), Some(MODEL_MISSING_ERROR));
    }

    #[test]
    fn speaker_label_availability_should_prioritize_platform_support() {
        let availability = speaker_label_availability_for(false, false, false);

        assert!(!availability.ready);
        assert_eq!(
            availability.reason.as_deref(),
            Some(UNSUPPORTED_PLATFORM_ERROR)
        );
    }

    #[test]
    fn labels_should_assign_overlapping_speaker_per_segment() {
        let out = apply_speaker_labels(
            &[w(0.0, 2.0, "hello"), w(2.0, 4.0, "hi there")],
            &[s(0.0, 2.0, 1), s(2.0, 4.0, 2)],
        );
        assert_eq!(out, "[00:00] Speaker 1: hello\n[00:02] Speaker 2: hi there");
    }

    #[test]
    fn labels_should_group_consecutive_same_speaker_segments() {
        let out = apply_speaker_labels(
            &[
                w(0.0, 1.0, "hello"),
                w(1.0, 2.0, "world"),
                w(2.0, 3.0, "hey"),
            ],
            &[s(0.0, 3.0, 1)],
        );
        assert_eq!(out, "[00:00] Speaker 1: hello world hey");
    }

    #[test]
    fn labels_should_leave_silence_gaps_plain() {
        let out = apply_speaker_labels(
            &[w(0.0, 1.0, "hello"), w(5.0, 6.0, "later")],
            &[s(0.0, 1.0, 1)],
        );
        assert_eq!(out, "[00:00] Speaker 1: hello\nlater");
    }

    #[test]
    fn labels_should_break_ties_toward_lowest_speaker_index() {
        // Transcript segment straddles two speakers with exactly equal overlap.
        let out = apply_speaker_labels(&[w(1.0, 3.0, "mid")], &[s(0.0, 2.0, 2), s(2.0, 4.0, 1)]);
        assert_eq!(out, "[00:01] Speaker 1: mid");
    }

    #[test]
    fn timestamps_should_use_minutes_and_seconds_under_an_hour() {
        assert_eq!(format_turn_timestamp(189.57), "03:09");
    }

    #[test]
    fn timestamps_should_use_hours_once_past_an_hour() {
        assert_eq!(format_turn_timestamp(3723.0), "1:02:03");
    }

    #[test]
    fn timestamps_should_floor_fractional_seconds() {
        assert_eq!(format_turn_timestamp(12.99), "00:12");
    }

    #[test]
    fn timestamps_should_clamp_negative_offsets_to_zero() {
        assert_eq!(format_turn_timestamp(-1.0), "00:00");
    }

    #[test]
    fn labels_should_return_plain_transcript_when_no_speakers() {
        let out = apply_speaker_labels(&[w(0.0, 1.0, "hello"), w(1.0, 2.0, "world")], &[]);
        assert_eq!(out, "hello world");
    }

    #[test]
    fn labels_should_return_empty_for_empty_transcript() {
        let out = apply_speaker_labels(&[], &[s(0.0, 1.0, 1)]);
        assert!(out.is_empty());
    }

    #[test]
    fn overlap_should_measure_half_open_window_intersection() {
        assert!((overlap(0.0, 2.0, 1.0, 3.0) - 1.0).abs() < 1e-6);
        assert_eq!(overlap(0.0, 1.0, 2.0, 3.0), 0.0);
        assert_eq!(overlap(1.0, 1.0, 0.0, 2.0), 0.0);
    }

    #[test]
    fn nemo_cli_relative_path_should_match_the_platform_layout() {
        let name = crate::platform::executable_name("nemo-speech");
        let expected = if cfg!(target_os = "linux") {
            format!("vendor/nemo-linux/bin/{name}")
        } else {
            format!("vendor/nemo/{name}")
        };

        assert_eq!(nemo_cli_relative_path(&name), expected);
    }

    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))]
    #[test]
    fn diarization_supported_should_be_true_on_supported_x86_64_targets() {
        assert!(diarization_supported());
    }

    #[cfg(not(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    )))]
    #[test]
    fn diarization_supported_should_be_false_on_other_targets() {
        assert!(!diarization_supported());
    }

    #[test]
    fn find_nemo_cli_should_resolve_the_vendored_sidecar() {
        let name = crate::platform::executable_name("nemo-speech");
        let expected = PathBuf::from(nemo_cli_relative_path(&name));
        let resolved = find_nemo_cli_path();

        assert!(
            resolved.ends_with(&expected),
            "expected {} to end with {}",
            resolved.display(),
            expected.display()
        );
        assert!(resolved.exists(), "missing sidecar: {}", resolved.display());
    }

    #[test]
    fn temp_paths_should_never_repeat_within_a_process() {
        // Regression: the CLI refuses to overwrite `-o` targets, so a
        // repeated name fails the whole labeling pass.
        let a = nemo_unique_temp_path("json");
        let b = nemo_unique_temp_path("json");
        assert_ne!(a, b);
        assert!(!a.exists(), "fresh temp path must not exist yet");
    }

    #[test]
    fn model_path_should_resolve_inside_a_models_dir() {
        // Regression: the bare-filename fallback let downloads land in
        // whatever the process CWD was (e.g. `src-tauri/`). The resolver
        // must always point inside a real `models/` folder in a checkout.
        let resolved = find_nemo_model_path();
        assert_eq!(
            resolved.file_name().and_then(|n| n.to_str()),
            Some(NEMO_MODEL_FILE)
        );
        assert_eq!(
            resolved
                .parent()
                .and_then(|d| d.file_name())
                .and_then(|n| n.to_str()),
            Some("models"),
            "weights must resolve inside models/, got {}",
            resolved.display()
        );
    }

    #[test]
    #[ignore]
    fn diarize_file_should_label_fixture_wav() {
        // Live sidecar test (see workspace.rs precedent): needs the vendored
        // binary + GGUF weights. Proves the fixed spawn path end to end,
        // including the never-pre-create `-o` contract.
        let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/probes");
        let wav = test_dir.join("speech_test.wav");
        if !wav.exists() {
            eprintln!("SKIP: speech_test.wav missing");
            return;
        }
        if !find_nemo_cli_path().exists() || !find_nemo_model_path().exists() {
            eprintln!("SKIP: nemo sidecar or model missing");
            return;
        }
        let segs = diarize_file(&wav, 6.0).expect("diarize fixture");
        assert!(!segs.is_empty(), "fixture must yield speaker segments");
        assert!(
            segs.iter().all(|s| s.end >= s.start),
            "segment windows must be well-formed"
        );
    }

    #[test]
    #[ignore]
    fn diarize_file_should_label_mp3_meeting_fixture() {
        // Multi-speaker meeting clip (mp3 container): proves the full
        // production path — symphonia decode of a non-wav import, temp WAV
        // staging, spawn, `-o` parse. Needs vendored binary + GGUF weights.
        let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/audio");
        let mp3 = test_dir.join("diarized-test.mp3");
        if !mp3.exists() {
            eprintln!("SKIP: diarized-test.mp3 missing");
            return;
        }
        if !find_nemo_cli_path().exists() || !find_nemo_model_path().exists() {
            eprintln!("SKIP: nemo sidecar or model missing");
            return;
        }
        let segs = diarize_file(&mp3, 600.0).expect("diarize mp3 fixture");
        assert!(!segs.is_empty(), "meeting must yield speaker segments");
        assert!(
            segs.iter().all(|s| s.end >= s.start),
            "segment windows must be well-formed"
        );
        let mut speakers: Vec<u32> = segs.iter().map(|s| s.speaker).collect();
        speakers.sort_unstable();
        speakers.dedup();
        eprintln!(
            "meeting speakers: {speakers:?} across {} segments",
            segs.len()
        );
    }
}
