//! Driving `whisper-cli` as a subprocess, and deciding whether to trust the GPU.
//!
//! The risky code in the app lives here. A Vulkan or CUDA backend can initialise
//! cleanly and exit 0 while computing a wrong transcript -- observed on an AMD
//! Vega 8, where fp16 kernels truncated a 6.5s clip to 2s and invented
//! sentences. So the GPU path is verified by *output*: a bundled probe clip is
//! transcribed and compared against a CPU ground truth, and every job also
//! checks that whisper-cli actually covered the audio it was given.
//!
//! `transcribe_timeout` lives here rather than in `output.rs` because it sizes
//! this subprocess's budget from the model's cost and the host's measured rate.

use anyhow::{Context, Result};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use wait_timeout::ChildExt;

use super::calibration::{effective_cost_rate, model_cost_units, TIMEOUT_SAFETY_FACTOR};
use super::capability::is_out_of_memory_failure;
use super::catalog::{
    find_whisper_cli_path, find_whisper_gpu_cli_path, find_whisper_model_path_for_file,
};
use super::model_spec::model_requirements;
use super::output::{
    gpu_backend_confirmed, parse_whisper_output, parse_whisper_segments, unique_temp_path,
    write_temp_wav_16k, WhisperSegment,
};
use super::WHISPER_MODEL_PATH;
use crate::settings::GpuProbeMode;
use crate::temp_guard::remove_on_drop;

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
/// Ground-truth transcript of the embedded probe clip (`assets/probes/speech_test.wav`)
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
/// the fp16 kernels the probe had already rejected); 7 = confirmed hardware
/// Vulkan required (bug: no Vulkan ICD silently fell back to CPU, and the
/// correct transcript made the probe report a GPU pass).
pub(crate) const GPU_PROBE_REV: u32 = 7;
/// Probe audio, embedded at compile time so no runtime fixture file is needed.
const GPU_PROBE_WAV: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/probes/speech_test.wav"
));

/// Decodes the embedded self-test clip to 16 kHz mono samples.
///
/// Shared by the GPU probe and the Models-page model test so both exercise the
/// real preprocessing path rather than a hand-built sample array.
pub(crate) fn probe_samples() -> Result<Vec<f32>> {
    let tmp = unique_temp_path("probe.wav");
    let _guard = remove_on_drop(tmp.clone());
    std::fs::write(&tmp, GPU_PROBE_WAV)
        .with_context(|| format!("cannot stage probe wav at {}", tmp.display()))?;
    crate::audio_decode::decode_to_16k_mono(&tmp).map(|(samples, _)| samples)
}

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
    let b: Vec<&str> = reference_norm
        .split(' ')
        .filter(|w| !w.is_empty())
        .collect();
    if a.is_empty() || b.is_empty() {
        return if a.is_empty() && b.is_empty() {
            1.0
        } else {
            0.0
        };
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

/// whisper-cli is a console-subsystem binary on Windows: spawned plainly, every
/// run pops a visible console window — and users close it, killing transcription
/// mid-flight. Hide it there; stdout/stderr are redirected on every platform.
#[cfg(windows)]
pub(crate) fn hidden_whisper_command(cli: &PathBuf) -> Command {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut cmd = Command::new(cli);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(not(windows))]
pub(crate) fn hidden_whisper_command(cli: &PathBuf) -> Command {
    Command::new(cli)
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
/// and checks for the reference phrase. Returns true only when a rung produces
/// the reference output with a confirmed hardware Vulkan backend. Missing
/// binary/model/audio, a silent CPU fallback, a software adapter, an output
/// mismatch, or a GPU execution error all return false. Runs once per binary
/// version from a background thread.
pub(crate) fn run_gpu_probe() -> bool {
    let cli = find_whisper_gpu_cli_path();
    if !cli.exists() {
        eprintln!(
            "gpu probe: GPU whisper-cli missing at {} — GPU denied (nothing to verify against)",
            cli.display()
        );
        return false;
    }
    if !find_whisper_model_path_for_file(GPU_PROBE_MODEL).exists() {
        eprintln!("gpu probe: {GPU_PROBE_MODEL} missing — GPU denied (nothing to verify against)");
        return false;
    }
    // Decode through the real preprocessing path so the probe exercises what
    // production transcriptions exercise.
    let samples = match probe_samples() {
        Ok(samples) => samples,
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
        match transcribe_via_cli_inner(&samples, GPU_PROBE_MODEL, None, None, true, mode, true)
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
    PROBED_GPU_MODE.get().map_or(GpuProbeMode::Cpu, |m| {
        GpuProbeMode::from_u8(m.load(Ordering::Relaxed))
    })
}

/// Returns the strict-mode rejection reason when a GPU run did not confirm a
/// hardware Vulkan backend. Non-strict callers keep the permissive fallback.
fn backend_confirmation_error(
    use_gpu: bool,
    require_gpu_backend: bool,
    stderr: &str,
) -> Option<&'static str> {
    (use_gpu && require_gpu_backend && !gpu_backend_confirmed(stderr))
        .then_some("whisper-cli did not confirm a hardware Vulkan backend")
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
/// - `--device 0` is gated on a confirmed hardware Vulkan backend: on this
///   hardware the CPU fallback is ~30× slower, so a silent fallback would look
///   like a hang. `require_gpu_backend` makes the probe reject that fallback;
///   production keeps the warning and returns the transcript.
/// - All temp files are removed on every exit path via scopeguard.
pub(super) fn transcribe_via_cli_inner(
    samples: &[f32],
    model_file: &str,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    use_gpu: bool,
    mode: GpuProbeMode,
    require_gpu_backend: bool,
) -> Result<(String, f32, Vec<WhisperSegment>)> {
    // Linux has separate CPU and Vulkan binaries; a forced GPU setting on a
    // machine without the Vulkan sidecar (or without libvulkan.so.1) must fall
    // back to CPU instead of failing the job.
    let (cli, use_gpu, mode) = if use_gpu {
        let gpu_cli = find_whisper_gpu_cli_path();
        if gpu_cli.exists() {
            (gpu_cli, true, mode)
        } else {
            eprintln!(
                "whisper-cli: GPU binary missing at {} — falling back to CPU",
                gpu_cli.display()
            );
            (find_whisper_cli_path(), false, GpuProbeMode::Cpu)
        }
    } else {
        (find_whisper_cli_path(), false, mode)
    };
    if !cli.exists() {
        anyhow::bail!(
            "whisper-cli not found at {} - build it per BUILD_WHISPER_CLI.md or place it next to the app executable",
            cli.display()
        );
    }
    let file = if model_file.trim().is_empty() {
        WHISPER_MODEL_PATH
    } else {
        model_file.trim()
    };
    // Keep the weights leased for the whole child-process lifetime so deleting
    // them cannot race a running transcription on any OS.
    let _lease = super::model_use::lease_model(file);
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
    let _guard_wav = remove_on_drop(temp_wav.clone());
    let _guard_out = remove_on_drop(temp_out.clone());
    let _guard_err = remove_on_drop(temp_err.clone());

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

    let out_file = std::fs::File::create(&temp_out).with_context(|| {
        format!(
            "failed to create {} for stdout redirect",
            temp_out.display()
        )
    })?;
    let err_file = std::fs::File::create(&temp_err).with_context(|| {
        format!(
            "failed to create {} for stderr redirect",
            temp_err.display()
        )
    })?;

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
    // (≈130s on this hardware). The probe requires positive hardware-backed
    // Vulkan evidence; production keeps the warning and returns the transcript
    // so a driver/GPU regression is visible instead of looking like a hang.
    if let Some(message) = backend_confirmation_error(use_gpu, require_gpu_backend, &stderr) {
        anyhow::bail!(
            "{message}; stderr tail:\n{}",
            &stderr[stderr.len().saturating_sub(2000)..]
        );
    }
    if use_gpu && !gpu_backend_confirmed(&stderr) {
        eprintln!(
            "WARN: whisper-cli did not confirm a hardware Vulkan backend — possible CPU/software fallback (will be ~30× slower). stderr tail:\n{}",
            &stderr[stderr.len().saturating_sub(2000)..]
        );
    }

    if !status.success() {
        // An out-of-memory abort is not a generic failure: the driver refused an
        // allocation and llama.cpp hit GGML_ASSERT, so waiting longer cannot help.
        // Name the cause so the UI can suggest CPU rather than showing a raw exit
        // code the user cannot act on.
        if is_out_of_memory_failure(&stderr) {
            let peak_mb = model_requirements(&model).peak_bytes.unwrap_or(0) / (1024 * 1024);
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
/// Whether a GPU run's output is too short to trust and should be redone on CPU.
///
/// The thresholds are policy, not mechanics, so they live apart from the
/// subprocess: `[BLANK_AUDIO]` and a truncated clip must both be able to
/// trigger the retry without a child process ever being spawned.
fn coverage_retry_needed(use_gpu: bool, clip_secs: f32, coverage: f32) -> bool {
    use_gpu && clip_secs >= COVERAGE_MIN_AUDIO_SECS && coverage < COVERAGE_MIN_RATIO
}

pub(crate) fn transcribe_via_cli(
    samples: &[f32],
    model_file: &str,
    language: Option<&str>,
    initial_prompt: Option<&str>,
    use_gpu: bool,
    mode: GpuProbeMode,
) -> Result<(String, Vec<WhisperSegment>)> {
    let clip_secs = samples.len() as f32 / 16000.0;
    let (transcript, coverage, segments) = transcribe_via_cli_inner(
        samples,
        model_file,
        language,
        initial_prompt,
        use_gpu,
        mode,
        false,
    )?;
    // Coverage guard (GPU path only): a silently-degraded GPU backend returns
    // exit 0 with truncated output (observed: 2.0s of segments from a 6.5s
    // clip). Timestamped-segment coverage far below the audio length on
    // audible, non-trivial audio means the transcript can't be trusted —
    // retry once on CPU. False positives cost one extra CLI call and still
    // return a transcript; they never corrupt output (the retry calls the
    // inner function directly, so it cannot recurse).
    if coverage_retry_needed(use_gpu, clip_secs, coverage) && audio_is_audible(samples) {
        eprintln!("whisper-cli: low segment coverage on GPU path — retrying once on CPU");
        let (cpu_transcript, _, cpu_segments) = transcribe_via_cli_inner(
            samples,
            model_file,
            language,
            initial_prompt,
            false,
            GpuProbeMode::Cpu,
            false,
        )?;
        return Ok((cpu_transcript, cpu_segments));
    }
    Ok((transcript, segments))
}

/// Timeout for `whisper-cli`: `max(MIN, clip_secs * cost_units * k * safety)`.
///
/// Both clip length and model size matter, and the model term dominates: on a
/// Vega 8, `medium` needed 131s for a 7.5s clip where `tiny` needed 4.0s. A flat
/// clip-length budget cannot express that, and the 30s floor it used to apply
/// killed every model above `base`. `device_factor` halves the budget on the GPU
/// path, where the same work measured ~2x faster.
pub(crate) fn transcribe_timeout(clip_secs: f32, model_file: &str, mode: GpuProbeMode) -> Duration {
    const MIN_TIMEOUT_SECS: f32 = 30.0;
    let device_factor = if mode == GpuProbeMode::Cpu { 1.0 } else { 0.5 };
    let budget = clip_secs.max(1.0)
        * model_cost_units(model_file)
        * effective_cost_rate()
        * TIMEOUT_SAFETY_FACTOR
        * device_factor;
    Duration::from_secs_f32(budget.max(MIN_TIMEOUT_SECS))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use wait_timeout::ChildExt;

    /// The coverage guard is the backstop for a GPU backend that exits 0 with
    /// truncated output. Its thresholds were previously only reachable through a
    /// real subprocess, so they were untested.
    #[test]
    fn coverage_guard_should_retry_a_long_gpu_clip_that_covers_too_little_audio() {
        assert!(coverage_retry_needed(true, 6.5, 0.31));
    }

    #[test]
    fn coverage_guard_should_never_retry_the_cpu_path() {
        // Even a hopeless coverage figure is not a reason to re-run on CPU.
        assert!(!coverage_retry_needed(false, 6.5, 0.0));
    }

    #[test]
    fn coverage_guard_should_never_retry_a_short_clip() {
        // Short utterances can legitimately cover a fraction of their window.
        assert!(!coverage_retry_needed(true, 5.99, 0.0));
        // The floor itself does retry, so the boundary is inclusive.
        assert!(coverage_retry_needed(true, COVERAGE_MIN_AUDIO_SECS, 0.0));
    }

    #[test]
    fn coverage_guard_should_accept_output_at_or_above_the_minimum_ratio() {
        assert!(!coverage_retry_needed(true, 6.5, COVERAGE_MIN_RATIO));
        assert!(!coverage_retry_needed(true, 6.5, 1.0));
        // Just under the threshold is the case the guard exists for.
        assert!(coverage_retry_needed(true, 6.5, COVERAGE_MIN_RATIO - 0.01));
    }

    #[test]
    fn backend_confirmation_error_should_be_none_when_gpu_is_not_strict() {
        let cpu = "whisper_backend_init_cpu: using CPU backend\n";
        assert!(backend_confirmation_error(false, true, cpu).is_none());
        assert!(backend_confirmation_error(true, false, cpu).is_none());
    }

    #[test]
    fn backend_confirmation_error_should_reject_strict_gpu_run_without_hardware_vulkan() {
        let cpu = "whisper_backend_init_cpu: using CPU backend\n";
        assert!(backend_confirmation_error(true, true, cpu).is_some());
    }

    #[test]
    fn backend_confirmation_error_should_accept_strict_gpu_run_with_hardware_vulkan() {
        let gpu = "whisper_backend_init_gpu: using Vulkan0 backend\n";
        assert!(backend_confirmation_error(true, true, gpu).is_none());
    }

    #[test]
    fn backend_confirmation_error_should_reject_software_vulkan_backend() {
        let llvmpipe = "ggml_vulkan: 0 = LLVMpipe (LLVM 17.0.6, 256 bits)\n";
        assert!(backend_confirmation_error(true, true, llvmpipe).is_some());
    }

    use super::super::testutil::load_test_wav_16k;

    #[test]
    fn normalize_for_match_should_lowercase_and_strip_punctuation() {
        assert_eq!(
            normalize_for_match("Hello, THIS is a test... of the Dictation Pipeline!"),
            "hello this is a test of the dictation pipeline"
        );
    }

    #[test]
    fn word_similarity_should_score_identical_empty_and_partial() {
        assert_eq!(word_similarity("hello world", "hello world"), 1.0);
        assert_eq!(word_similarity("", "hello world"), 0.0);
        assert_eq!(word_similarity("", ""), 1.0);
        assert!(word_similarity("hello world", "hello there world") > 0.6);
    }

    #[test]
    fn probe_text_matches_should_accept_cpu_reject_truncated() {
        assert!(probe_text_matches("Hello this is a test of the Dictation Pipeline. Please transcribe this sentence correctly."));
        assert!(!probe_text_matches("Hello, this test is a test."));
        assert!(!probe_text_matches(""));
    }

    #[test]
    fn probe_text_matches_should_accept_minor_drift() {
        assert!(probe_text_matches(
            "Hello this is a test of the dictation pipeline. Transcribe this sentence correctly."
        ));
    }

    #[test]
    fn probe_text_matches_should_reject_fluent_confabulation() {
        assert!(!probe_text_matches(
            "Hello, this is Tessa Blime. Please subscribe and send it quickly."
        ));
    }

    #[test]
    fn parse_segment_end_should_parse_valid_reject_garbage() {
        assert_eq!(
            parse_segment_end("[00:00:00.000 --> 00:00:03.600]   Hello"),
            Some(3.6)
        );
        assert_eq!(
            parse_segment_end("[00:01:02.500 --> 00:01:05.680]   x"),
            Some(65.68)
        );
        assert_eq!(parse_segment_end("no timestamp here"), None);
        assert_eq!(parse_segment_end("[00:00:03.600]   missing arrow"), None);
        assert_eq!(
            parse_segment_end("whisper_print_timings: total time = 3.0s"),
            None
        );
    }

    #[test]
    fn segment_coverage_should_measure_span() {
        let out = "[00:00:00.000 --> 00:00:02.000]   Hello, this test is a test.\n";
        assert!((segment_coverage(out, 6.5) - 2.0 / 6.5).abs() < 0.001);
        let full = "[00:00:00.000 --> 00:00:03.600]   a\n[00:00:03.600 --> 00:00:06.500]   b\n";
        assert!((segment_coverage(full, 6.5) - 1.0).abs() < 0.001);
        assert_eq!(segment_coverage("", 6.5), 0.0);
        assert_eq!(segment_coverage(full, 0.0), 0.0);
    }

    #[test]
    fn probe_samples_should_decode_the_bundled_clip_as_audible_speech() {
        // Both the GPU probe and the Models-page model test feed this clip to
        // whisper, so a broken embed or decoder must fail here, not at runtime.
        let samples = probe_samples().expect("bundled probe clip should decode");
        assert!(
            audio_is_audible(&samples),
            "the probe clip must carry real speech"
        );
        let secs = samples.len() as f32 / 16_000.0;
        assert!(
            (1.0..20.0).contains(&secs),
            "unexpected probe length: {secs}s"
        );
    }

    #[test]
    fn audio_is_audible_should_reject_silence_and_empty() {
        assert!(!audio_is_audible(&[]));
        assert!(!audio_is_audible(&vec![0.0f32; 16000]));
        assert!(!audio_is_audible(&vec![0.001f32; 16000]));
        assert!(audio_is_audible(&vec![0.1f32; 16000]));
    }

    #[test]
    fn transcribe_timeout_should_never_below_30s_floor() {
        assert_eq!(
            transcribe_timeout(1.0, "ggml-tiny.bin", GpuProbeMode::Cpu),
            Duration::from_secs(30)
        );
        assert_eq!(
            transcribe_timeout(2.8, "ggml-base.bin", GpuProbeMode::Cpu),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn transcribe_timeout_should_scale_with_clip_length() {
        let m = "ggml-medium.bin";
        // budget = clip * 17.5 * 2.0 on CPU.
        // budget = clip * 32.8 units * 0.5316 s/unit * 2.0 safety, on CPU.
        assert_eq!(
            transcribe_timeout(10.0, m, GpuProbeMode::Cpu).as_secs(),
            348
        );
        assert_eq!(
            transcribe_timeout(30.0, m, GpuProbeMode::Cpu).as_secs(),
            1046
        );
        assert_eq!(
            transcribe_timeout(60.0, m, GpuProbeMode::Cpu).as_secs(),
            2092
        );
    }

    #[test]
    fn transcribe_timeout_should_scale_with_model_size() {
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
            assert!(
                budget >= measured,
                "{model} budget {budget}s must cover measured {measured}s"
            );
            assert!(
                budget >= previous,
                "{model} budget must not regress from the smaller model"
            );
            previous = budget;
        }
        // Ordering still holds among models that clear the floor.
        assert!(secs("ggml-base.bin") < secs("ggml-small.bin"));
        assert!(secs("ggml-small.bin") < secs("ggml-medium.bin"));
    }

    #[test]
    fn transcribe_timeout_should_halve_budget_on_gpu() {
        let m = "ggml-medium.bin";
        assert_eq!(
            transcribe_timeout(10.0, m, GpuProbeMode::GpuF16),
            transcribe_timeout(10.0, m, GpuProbeMode::Cpu) / 2
        );
    }

    #[test]
    fn transcribe_timeout_should_let_large_models_finish() {
        let clip = 7.5;
        for model in [
            "ggml-small.bin",
            "ggml-medium.bin",
            "ggml-distil-medium.en.bin",
        ] {
            for mode in [
                GpuProbeMode::Cpu,
                GpuProbeMode::GpuF16,
                GpuProbeMode::GpuF32,
            ] {
                let t = transcribe_timeout(clip, model, mode);
                assert!(
                    t > Duration::from_secs(30),
                    "{model} on {mode:?} must exceed the old 30s ceiling, got {t:?}"
                );
            }
        }
    }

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
        for mode in [
            GpuProbeMode::Cpu,
            GpuProbeMode::GpuF16,
            GpuProbeMode::GpuF32,
        ] {
            assert_eq!(GpuProbeMode::from_u8(mode.as_u8()), mode);
        }
    }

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

    #[test]
    fn wait_timeout_should_detect_and_kill_hung_child() {
        // `ping -n` counts echo requests on Windows, but `-n` means "numeric
        // output" on Unix, where `31` would be treated as the destination and
        // exit immediately. Use the platform's natural long-running command.
        let mut command = if cfg!(windows) {
            let mut command = std::process::Command::new("ping");
            command.args(["-n", "31", "127.0.0.1"]);
            command
        } else {
            let mut command = std::process::Command::new("sleep");
            command.arg("30");
            command
        };
        let mut child = command
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn long-running child");
        let started = std::time::Instant::now();
        let waited = child.wait_timeout(Duration::from_secs(2)).unwrap();
        assert!(waited.is_none(), "long-running child should not exit in 2s");
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "kill should be prompt, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    #[ignore]
    fn transcribe_via_cli_should_transcribe_sample_wav() {
        let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/probes");
        let speech = test_dir.join("speech_test.wav");
        if !speech.exists() {
            eprintln!("SKIP: speech_test.wav missing");
            return;
        }
        let samples = load_test_wav_16k(&speech).expect("load speech_test.wav");
        let t0 = std::time::Instant::now();
        let text = transcribe_via_cli(
            &samples,
            "ggml-base.en.bin",
            None,
            None,
            true,
            GpuProbeMode::GpuF16,
        )
        .expect("transcribe_via_cli")
        .0;
        let elapsed = t0.elapsed().as_secs_f32();
        println!("transcribe_via_cli: {elapsed:.2}s -> \"{text}\"");
        assert!(!text.trim().is_empty(), "transcript must not be empty");
        assert!(
            !text.contains('['),
            "bracket non-speech tags should be stripped: {text}"
        );
        assert!(elapsed < 15.0, "too slow for Vulkan path: {elapsed:.2}s");
    }

    #[test]
    #[ignore]
    fn transcribe_via_cli_should_return_empty_for_noise() {
        let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/probes");
        for name in ["noise_loud.wav", "noise_crackle.wav", "silence.wav"] {
            let p = test_dir.join(name);
            if !p.exists() {
                eprintln!("SKIP: {name} missing");
                continue;
            }
            let samples = load_test_wav_16k(&p).expect("load noise sample");
            let text = transcribe_via_cli(
                &samples,
                "ggml-base.en.bin",
                None,
                None,
                true,
                GpuProbeMode::GpuF16,
            )
            .expect("transcribe_via_cli")
            .0;
            println!("{name}: -> \"{text}\"");
            assert!(
                text.trim().is_empty(),
                "{name} should yield empty transcript, got \"{text}\""
            );
        }
    }
}
