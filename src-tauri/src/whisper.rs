#[cfg(test)]
use anyhow::{Context, Result};
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use std::time::Duration;
#[cfg(test)]
use wait_timeout::ChildExt;

pub(crate) const WHISPER_MODEL_PATH: &str = "models/ggml-distil-medium.en.bin";

#[cfg(test)]
use crate::settings::GpuProbeMode;

// ─────────────────────────────────────────────────────────────────────────────
// Submodules — split out from this file; see .project/plans/whisper-module-split-plan.md
// ─────────────────────────────────────────────────────────────────────────────

mod calibration;
mod capability;
mod catalog;
mod model_spec;
mod output;
mod process;
mod provider;

pub(crate) use calibration::{calibrate_host, record_host_cost_rate, CALIBRATION_REV};
pub(crate) use catalog::{
    find_whisper_cli_path, find_whisper_model_path_for_file, get_api_key, is_allowed_model,
    list_available_models, resource_candidate, set_api_key, set_resource_dir, WhisperModelInfo,
};
pub(crate) use model_spec::model_requirements;
pub(crate) use output::{write_temp_wav_16k, WhisperSegment};
pub(crate) use process::{
    hidden_whisper_command, probed_gpu_mode, run_gpu_probe, seed_gpu_mode_from_cache,
    whisper_cli_version, GPU_PROBE_REV,
};
pub(crate) use provider::{
    cloud_model_allowed, provider_for, GroqProvider, OpenAIProvider, OpenRouterProvider,
    WhisperProvider,
};

// Widened to `pub(super)` for the test module, which still lives here until the
// tests are relocated alongside their subjects (plan Phase 4).
#[cfg(test)]
use calibration::{cost_rate_for, COST_RATE_PER_UNIT};
#[cfg(test)]
use capability::{
    capability_from_peak, capability_hint, format_memory, model_capability, ModelCapability,
    MEMORY_RESERVE_BYTES, TIGHT_SLACK_BYTES,
};
#[cfg(test)]
use model_spec::{HeaderVocab, ModelRequirements};
#[cfg(test)]
use capability::is_out_of_memory_failure;
#[cfg(test)]
use output::{
    is_pure_nonspeech_marker, parse_whisper_output, stderr_has_vulkan_backend,
    strip_timestamp_prefix,
};
#[cfg(test)]
use process::{
    audio_is_audible, normalize_for_match, parse_segment_end, probe_text_matches,
    record_gpu_mode, segment_coverage, transcribe_timeout, transcribe_via_cli, word_similarity,
};

#[cfg(test)]
use calibration::{model_cost_units, TIMEOUT_SAFETY_FACTOR};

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
