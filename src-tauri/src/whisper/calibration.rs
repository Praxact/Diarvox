//! Host speed calibration: how long this machine takes per unit of model cost.
//!
//! A model's relative cost is a property of the model, but converting those
//! units to wall-clock seconds is a property of the hardware. That conversion
//! is measured once by timing `tiny`, then cached — a host an order of
//! magnitude faster than the machine the fallback was fitted on would
//! otherwise be served timeouts sized for the slow one.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use crate::settings::GpuProbeMode;
use crate::temp_guard::remove_on_drop;

use super::catalog::find_whisper_cli_path;
use super::output::unique_temp_path;
use super::process::{transcribe_via_cli_inner, whisper_cli_version};

/// Headroom over the measured cost. Load contention (Chrome sharing the iGPU)
/// and background work inflate wall-clock unpredictably, and a killed
/// transcription loses the user's utterance — the asymmetry strongly favours
/// waiting over a false timeout.
pub(super) const TIMEOUT_SAFETY_FACTOR: f32 = 2.0;

/// Cost units per wall-clock second, fitted on an AMD Vega 8 (8 logical cores,
/// 7.6 GB) with whisper-cli 1.9.3-dev in greedy mode, against five models
/// measured over `assets/probes/speech_test.wav`. Units are relative to `tiny = 1.0`; the fit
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
const CALIBRATION_PROBE_WAV: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/probes/speech_test.wav"
));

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
/// A cost rate is usable only when finite and strictly positive.
fn usable_rate(value: &f64) -> bool {
    value.is_finite() && *value > 0.0
}

fn host_rate_per_unit() -> Option<f64> {
    HOST_COST_RATE
        .get()
        .map(|slot| f64::from_bits(slot.load(Ordering::Relaxed)))
        .filter(usable_rate)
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
        .filter(usable_rate)
        .map_or(COST_RATE_PER_UNIT, |value| value as f32)
}

/// The scale this process will actually use.
pub(super) fn effective_cost_rate() -> f32 {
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
    let _guard = remove_on_drop(tmp.clone());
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
    // Diagnostic probe: fixed calibration clip; bypass the speech gate.
    // The inner call bypasses the coverage retry so the timing reflects one run.
    if let Err(e) = transcribe_via_cli_inner(
        &samples,
        CALIBRATION_MODEL,
        None,
        None,
        false,
        GpuProbeMode::Cpu,
        false,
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
    let cost_rate = f64::from(elapsed)
        / (f64::from(clip_secs) * f64::from(model_cost_units(CALIBRATION_MODEL)));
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
pub(super) fn model_cost_units(model_file: &str) -> f32 {
    MODEL_COST_UNITS
        .iter()
        .filter(|(prefix, _)| model_file.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len())
        .map_or(50.3, |(_, units)| *units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_cost_should_match_prefix_regardless_of_suffix() {
        assert_eq!(
            model_cost_units("ggml-small.en.bin"),
            model_cost_units("ggml-small.bin")
        );
        assert_eq!(
            model_cost_units("ggml-base.en.bin"),
            model_cost_units("ggml-base.bin")
        );
        assert_eq!(
            model_cost_units("ggml-tiny.en.bin"),
            model_cost_units("ggml-tiny.bin")
        );
        // Unknown files get worst-case headroom rather than the 30s floor.
        assert_eq!(model_cost_units("ggml-unknown.bin"), 50.3);
    }

    #[test]
    fn large_models_should_cost_more_than_medium() {
        assert!(model_cost_units("ggml-large-v3.bin") > model_cost_units("ggml-medium.bin"));
        assert!(model_cost_units("ggml-large-v3-turbo.bin") > model_cost_units("ggml-medium.bin"));
        assert!(
            model_cost_units("ggml-large-v3.bin") <= model_cost_units("ggml-unknown.bin"),
            "the unknown-model fallback must be at least the worst known model"
        );
    }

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

    #[test]
    fn calibration_should_rescale_timeout_budgets() {
        let m = "ggml-medium.bin";
        let clip = 7.5;
        let budget_with = |rate: f64| {
            (clip * model_cost_units(m) * cost_rate_for(Some(rate)) * TIMEOUT_SAFETY_FACTOR)
                .max(30.0)
        };

        let baseline = budget_with(f64::from(COST_RATE_PER_UNIT));
        // The fallback rate came from this machine, so it must clear the work
        // actually measured here.
        assert!(
            baseline >= 131.0,
            "baseline {baseline} must clear the measured 131s"
        );

        // Twice as fast -> half the rate -> half the budget.
        let faster = budget_with(f64::from(COST_RATE_PER_UNIT) / 2.0);
        assert!(
            (faster - baseline / 2.0).abs() < 1.0,
            "{faster} should be half of {baseline}"
        );

        // Half as fast -> double the rate -> double the budget.
        let slower = budget_with(f64::from(COST_RATE_PER_UNIT) * 2.0);
        assert!(
            (slower - baseline * 2.0).abs() < 1.0,
            "{slower} should be double of {baseline}"
        );
        assert!(
            faster < baseline && baseline < slower,
            "faster < baseline < slower"
        );
    }

    #[test]
    fn a_faster_host_must_never_get_a_larger_budget() {
        let m = "ggml-medium.bin";
        let clip = 7.5;
        let budget_with = |rate: f64| {
            (clip * model_cost_units(m) * cost_rate_for(Some(rate)) * TIMEOUT_SAFETY_FACTOR)
                .max(30.0)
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
}
