//! Echo cancellation for dictation.
//!
//! Microphone and system-loopback audio are both 16 kHz mono. The system
//! stream is the far-end reference; the returned buffer is the cleaned
//! microphone stream. Only AEC3 is enabled: noise suppression and automatic
//! gain would alter dictation audio beyond removing echo.

use aec3::nodes::audio::AudioFormat;
use aec3::pipelines::linear;
use anyhow::{Context, Result};

pub(crate) const AEC_SAMPLE_RATE: u32 = 16_000;
pub(crate) const AEC_FRAME_SAMPLES: usize = 160;

/// Prefer AEC3's linear-filter output when the residual suppressor preserves
/// at least this fraction of the linear output's RMS. Heavy suppression means
/// the clip was predominantly speaker echo, where the suppressed output is safer.
// yagni: fixed threshold calibrated from real double-talk captures; make it
// adaptive if quiet speech over loud playback is misclassified.
const LINEAR_OUTPUT_MIN_SUPPRESSED_RATIO: f32 = 0.4;

pub(crate) fn cancel_echo(mic: &[f32], system: &[f32], system_lead_secs: f64) -> Result<Vec<f32>> {
    if mic.is_empty() {
        return Ok(Vec::new());
    }

    let format = AudioFormat::ten_ms(AEC_SAMPLE_RATE, 1);
    let mut pipeline = linear::builder(format, format)
        .enable_high_pass_filter(false)
        .enable_noise_suppression(false)
        .enable_gain_controller2(false)
        .enable_post_filter(false)
        .export_linear_output(true)
        .build()
        .context("failed to build AEC pipeline")?;

    let lead_samples = lead_sample_count(system.len(), system_lead_secs);

    // Feed the trimmed lead-in as render-only frames so AEC3 sees the far-end
    // timeline before microphone capture starts.
    for frame_start in (0..lead_samples).step_by(AEC_FRAME_SAMPLES) {
        let frame = padded_frame(&system[frame_start..lead_samples]);
        pipeline
            .handle_render_frame(&frame)
            .context("failed to feed AEC lead render frame")?;
    }

    let mut suppressed = Vec::with_capacity(mic.len());
    let mut linear = Vec::with_capacity(mic.len());
    let system_tail = &system[lead_samples..];
    for offset in (0..mic.len()).step_by(AEC_FRAME_SAMPLES) {
        let frame_len = (mic.len() - offset).min(AEC_FRAME_SAMPLES);
        let render = padded_frame(&system_tail[offset.min(system_tail.len())..]);
        pipeline
            .handle_render_frame(&render)
            .context("failed to feed AEC render frame")?;

        let capture = padded_frame(&mic[offset..]);
        let mut processed = [0.0f32; AEC_FRAME_SAMPLES];
        let produced = pipeline
            .process_capture_frame(&capture, &mut processed)
            .context("failed to process AEC capture frame")?;
        if !produced {
            processed.fill(0.0);
        }
        suppressed.extend_from_slice(&processed[..frame_len]);

        match pipeline
            .try_pull_linear_output()
            .context("failed to pull AEC linear output")?
        {
            Some(packet) => linear.extend_from_slice(&packet.payload().samples()[..frame_len]),
            None => linear.extend(std::iter::repeat_n(0.0, frame_len)),
        }
    }

    let linear_rms = super::rms_level(&linear);
    if linear_rms > 0.0
        && super::rms_level(&suppressed) >= linear_rms * LINEAR_OUTPUT_MIN_SUPPRESSED_RATIO
    {
        Ok(linear)
    } else {
        Ok(suppressed)
    }
}

fn lead_sample_count(system_len: usize, system_lead_secs: f64) -> usize {
    if !system_lead_secs.is_finite() || system_lead_secs <= 0.0 {
        return 0;
    }
    ((system_lead_secs * AEC_SAMPLE_RATE as f64).round() as usize).min(system_len)
}

fn padded_frame(samples: &[f32]) -> [f32; AEC_FRAME_SAMPLES] {
    let mut frame = [0.0f32; AEC_FRAME_SAMPLES];
    let count = samples.len().min(AEC_FRAME_SAMPLES);
    frame[..count].copy_from_slice(&samples[..count]);
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speech_like_noise(sample_count: usize) -> Vec<f32> {
        let mut state = 0x1234_5678u32;
        (0..sample_count)
            .map(|index| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let white = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
                let time = index as f32 / AEC_SAMPLE_RATE as f32;
                let envelope = 0.55 + 0.45 * (std::f32::consts::TAU * 3.0 * time).sin();
                white * envelope * 0.6
            })
            .collect()
    }

    fn delayed_echo(reference: &[f32], delay_ms: usize, gain: f32) -> Vec<f32> {
        let delay = delay_ms * AEC_SAMPLE_RATE as usize / 1000;
        let mut echo = vec![0.0f32; reference.len()];
        for (index, sample) in reference.iter().enumerate() {
            if index >= delay {
                echo[index] = sample * gain;
            }
        }
        echo
    }

    fn energy_db(samples: &[f32]) -> f32 {
        let mean_square =
            samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32;
        10.0 * mean_square.max(1e-20).log10()
    }

    fn attenuation_after_500_ms(dry: &[f32], processed: &[f32]) -> f32 {
        let start = AEC_SAMPLE_RATE as usize / 2;
        energy_db(&dry[start..]) - energy_db(&processed[start..])
    }

    #[test]
    fn silent_reference_preserves_microphone_length_and_energy() {
        let mic = speech_like_noise(AEC_SAMPLE_RATE as usize);
        let system = vec![0.0; mic.len()];

        let output = cancel_echo(&mic, &system, 0.0).unwrap();

        assert_eq!(output.len(), mic.len());
        let energy_change = (energy_db(&output) - energy_db(&mic)).abs();
        assert!(
            energy_change < 0.5,
            "silent reference changed microphone energy by {energy_change:.2} dB"
        );
    }

    #[test]
    fn system_lead_trim_advances_reference_by_expected_frame_count() {
        let lead_secs = 0.25;
        let reference = speech_like_noise(AEC_SAMPLE_RATE as usize * 2);
        let mut system = vec![0.0; (lead_secs * AEC_SAMPLE_RATE as f64) as usize];
        system.extend_from_slice(&reference);
        let mic = delayed_echo(&reference, 20, 0.6);

        assert_eq!(
            lead_sample_count(system.len(), lead_secs),
            25 * AEC_FRAME_SAMPLES
        );
        let output = cancel_echo(&mic, &system, lead_secs).unwrap();

        assert_eq!(output.len(), mic.len());
        let attenuation = attenuation_after_500_ms(&mic, &output);
        assert!(
            attenuation >= 3.0,
            "misaligned lead trim only attenuated echo by {attenuation:.2} dB"
        );
    }

    #[test]
    fn final_partial_frame_is_zero_padded_and_truncated_to_microphone_length() {
        let mic = speech_like_noise(AEC_FRAME_SAMPLES * 2 + 73);
        let system = vec![0.0; mic.len()];

        let frame = padded_frame(&mic[AEC_FRAME_SAMPLES * 2..]);
        assert_eq!(frame.len(), AEC_FRAME_SAMPLES);
        assert!(frame[73..].iter().all(|sample| *sample == 0.0));

        let output = cancel_echo(&mic, &system, 0.0).unwrap();
        assert_eq!(output.len(), mic.len());
    }

    #[test]
    fn synthetic_echoes_are_attenuated_after_500_ms() {
        for (delay_ms, gain) in [(20, 0.6), (60, 0.6)] {
            let system = speech_like_noise(AEC_SAMPLE_RATE as usize * 2);
            let mic = delayed_echo(&system, delay_ms, gain);

            let output = cancel_echo(&mic, &system, 0.0).unwrap();

            assert_eq!(output.len(), mic.len());
            let attenuation = attenuation_after_500_ms(&mic, &output);
            assert!(
                attenuation >= 3.0,
                "{delay_ms} ms echo only attenuated by {attenuation:.2} dB"
            );
        }
    }

    #[test]
    fn near_end_speech_over_echo_is_not_suppressed() {
        let system = speech_like_noise(AEC_SAMPLE_RATE as usize * 2);
        let echo = delayed_echo(&system, 20, 0.4);
        let near_end: Vec<f32> = (0..system.len())
            .map(|index| {
                0.3 * (std::f32::consts::TAU * 220.0 * index as f32 / AEC_SAMPLE_RATE as f32).sin()
            })
            .collect();
        let mic: Vec<f32> = echo.iter().zip(&near_end).map(|(e, n)| e + n).collect();

        let output = cancel_echo(&mic, &system, 0.0).unwrap();

        assert_eq!(output.len(), mic.len());
        let loss = energy_db(&mic) - energy_db(&output);
        assert!(
            loss < 1.0,
            "near-end speech over echo was attenuated by {loss:.2} dB"
        );
    }

    #[test]
    fn empty_and_short_inputs_do_not_panic() {
        assert!(cancel_echo(&[], &[], 0.0).unwrap().is_empty());

        let mic = speech_like_noise(AEC_FRAME_SAMPLES + 17);
        let short_system = speech_like_noise(31);
        let output = cancel_echo(&mic, &short_system, 0.0).unwrap();

        assert_eq!(output.len(), mic.len());
    }
}
