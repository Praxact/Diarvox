use anyhow::{Context, Result};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::Duration;
use wait_timeout::ChildExt;

#[cfg(test)]
use std::path::Path;

pub(crate) const WHISPER_MODEL_PATH: &str = "models/ggml-base.en.bin";

/// Finds `ggml-base.bin` next to the exe (for `target/release/transcribe.exe` double-click),
/// or in the project root (repo layout), or at `WHISPER_MODEL_PATH` from cwd.
pub(crate) fn find_whisper_model_path() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(WHISPER_MODEL_PATH);
            if p.exists() {
                return p;
            }
            // When exe is in `target/release` (or `target/release/deps` for tests),
            // the repo's `models/` dir is a few levels up. Walk up to find it.
            for ancestor in dir.ancestors() {
                let candidate = ancestor.join(WHISPER_MODEL_PATH);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
    }
    // Fallback to cwd-relative
    std::path::PathBuf::from(WHISPER_MODEL_PATH)
}

/// Resolves `whisper-cli.exe` at runtime. Shippable location is alongside
/// `transcribe.exe` (placed there by `bundle-whisper-cli.ps1`); dev fallback
/// walks up from the exe to find the repo's vendored `vendor/whisper/` copy.
/// Returns a path even if it doesn't exist — caller decides how to report.
pub(crate) fn find_whisper_cli_path() -> PathBuf {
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
fn write_temp_wav_16k(samples: &[f32]) -> Result<PathBuf> {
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

/// Clip-length-scaled timeout for `whisper-cli`, as `max(FLOOR, clip_secs * MULT)`.
///
/// The floor is deliberately generous (30s) because this is a hang-safety net,
/// not a performance budget: the Vega 8 iGPU is shared with Chrome, and during
/// testing Chrome contention pushed a 2.8s clip past the original 15s floor,
/// killing a legitimate transcription mid-encode. The multiplier gives long
/// dictations headroom proportional to their length.
fn transcribe_timeout(clip_secs: f32) -> Duration {
    Duration::from_secs_f32((clip_secs * 4.0).max(30.0))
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
/// - `--device 0` is gated on the `Vulkan0 backend` log line: on this hardware
///   the CPU fallback is ~30× slower, so a silent fallback would look like a hang.
/// - All temp files are removed on every exit path via scopeguard.
pub(crate) fn transcribe_via_cli(
    samples: &[f32],
    language: Option<&str>,
    initial_prompt: Option<&str>,
) -> Result<String> {
    let cli = find_whisper_cli_path();
    if !cli.exists() {
        anyhow::bail!(
            "whisper-cli not found at {} — build it per BUILD_WHISPER_CLI.md or place whisper-cli.exe next to transcribe.exe",
            cli.display()
        );
    }
    let model = find_whisper_model_path();
    if !model.exists() {
        anyhow::bail!(
            "Whisper model not found: {} — check {}",
            model.display(),
            WHISPER_MODEL_PATH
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
    let timeout = transcribe_timeout(clip_secs);
    println!(
        "whisper-cli: spawning {} -m {} -f {} --device 0 (clip {:.1}s, timeout {:.0}s)",
        cli.display(),
        model.display(),
        temp_wav.display(),
        clip_secs,
        timeout.as_secs_f32()
    );

    let out_file = std::fs::File::create(&temp_out)
        .with_context(|| format!("failed to create {} for stdout redirect", temp_out.display()))?;
    let err_file = std::fs::File::create(&temp_err)
        .with_context(|| format!("failed to create {} for stderr redirect", temp_err.display()))?;

    let mut cmd = Command::new(&cli);
    cmd.arg("-m").arg(&model);
    cmd.arg("-f").arg(&temp_wav);
    cmd.arg("-t").arg("4");
    cmd.arg("--device").arg("0");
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
    // --device 0 succeeds. If absent, this is a CPU fallback (≈130s on this
    // hardware) — surface a visible warning instead of silently regressing.
    let saw_vulkan = stderr_has_vulkan_backend(&stderr);
    if !saw_vulkan {
        eprintln!(
            "WARN: whisper-cli stderr did not contain Vulkan backend line — possible CPU fallback (will be ~30× slower). stderr tail:\n{}",
            &stderr[stderr.len().saturating_sub(2000)..]
        );
        // Proceed — transcript may still be valid, but the warning makes a driver/GPU
        // regression visible rather than looking like a hang.
    }

    if !status.success() {
        anyhow::bail!(
            "whisper-cli failed ({}): stdout tail {:?} stderr tail {:?}",
            status,
            &stdout[stdout.len().saturating_sub(500)..],
            &stderr[stderr.len().saturating_sub(1000)..]
        );
    }

    Ok(parse_whisper_output(&stdout, &stderr))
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
    #[test] fn transcribe_timeout_should_never_below_30s_floor() { assert_eq!(transcribe_timeout(1.0), Duration::from_secs(30)); assert_eq!(transcribe_timeout(2.8), Duration::from_secs(30)); assert_eq!(transcribe_timeout(7.0), Duration::from_secs(30)); }
    #[test] fn transcribe_timeout_should_scale_with_clip_length() { assert_eq!(transcribe_timeout(10.0), Duration::from_secs(40)); assert_eq!(transcribe_timeout(30.0), Duration::from_secs(120)); assert_eq!(transcribe_timeout(60.0), Duration::from_secs(240)); }
    #[test] fn stderr_has_vulkan_backend_should_detect_gpu_usage() { let gpu = "whisper_backend_init_gpu: using Vulkan0 backend\nwhisper_print_timings: total time = 3.0s\n"; assert!(stderr_has_vulkan_backend(gpu)); let cpu = "whisper_backend_init_cpu: using CPU backend\nwhisper_print_timings: total time = 130.0s\n"; assert!(!stderr_has_vulkan_backend(cpu)); let empty = ""; assert!(!stderr_has_vulkan_backend(empty)); }
    #[test] fn wait_timeout_should_detect_and_kill_hung_child() { let mut child = std::process::Command::new("ping").arg("-n").arg("31").arg("127.0.0.1").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().expect("spawn ping sleep"); let started = std::time::Instant::now(); let waited = child.wait_timeout(Duration::from_secs(2)).unwrap(); assert!(waited.is_none(), "ping child should not exit in 2s"); child.kill().unwrap(); child.wait().unwrap(); assert!(started.elapsed() < Duration::from_secs(5), "kill should be prompt, took {:?}", started.elapsed()); }
    #[test] #[ignore] fn transcribe_via_cli_should_transcribe_sample_wav() { let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/test"); let speech = test_dir.join("speech_test.wav"); if !speech.exists() { eprintln!("SKIP: speech_test.wav missing"); return; }         let samples = load_test_wav_16k(&speech).expect("load speech_test.wav");
        let t0 = std::time::Instant::now();
        let text = transcribe_via_cli(&samples, None, None).expect("transcribe_via_cli"); let elapsed = t0.elapsed().as_secs_f32(); println!("transcribe_via_cli: {elapsed:.2}s -> \"{text}\""); assert!(!text.trim().is_empty(), "transcript must not be empty"); assert!(!text.contains('['), "bracket non-speech tags should be stripped: {text}"); assert!(elapsed < 15.0, "too slow for Vulkan path: {elapsed:.2}s"); }
    #[test] #[ignore] fn transcribe_via_cli_should_return_empty_for_noise() { let test_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/test"); for name in ["noise_loud.wav", "noise_crackle.wav", "silence.wav"] { let p = test_dir.join(name); if !p.exists() { eprintln!("SKIP: {name} missing"); continue; }             let samples = load_test_wav_16k(&p).expect("load noise sample");
            let text = transcribe_via_cli(&samples, None, None).expect("transcribe_via_cli"); println!("{name}: -> \"{text}\""); assert!(text.trim().is_empty(), "{name} should yield empty transcript, got \"{text}\""); } }
}
