//! Bounded-memory resampling for meeting channels.
//!
//! Both capture paths produce interleaved `f32` at the device's native rate.
//! `StreamResampler` downmixes and converts that to 16 kHz mono in fixed-size
//! chunks, so a multi-hour meeting never has to sit in RAM (REQ-005).

use anyhow::{bail, Context, Result};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

use super::SAMPLE_RATE;

/// Rubato input chunk size in frames. 1024 frames is ~21 ms at 48 kHz: small
/// enough to keep latency irrelevant, large enough to avoid per-packet setup.
const RESAMPLE_CHUNK_FRAMES: usize = 1024;

pub(crate) struct StreamResampler {
    resampler: SincFixedIn<f32>,
    ratio: f64,
    channels: usize,
    chunk_size: usize,
    pending: Vec<f32>,
    delay_remaining: usize,
    input_frames: usize,
    emitted_frames: usize,
}

impl StreamResampler {
    pub(crate) fn new(input_rate: u32, channels: u16) -> Result<Self> {
        if input_rate == 0 {
            bail!("cannot resample audio with a sample rate of 0");
        }
        if channels == 0 {
            bail!("cannot resample audio with 0 channels");
        }

        let ratio = SAMPLE_RATE as f64 / input_rate as f64;
        let params = SincInterpolationParameters {
            sinc_len: 256,
            f_cutoff: 0.95,
            interpolation: SincInterpolationType::Linear,
            oversampling_factor: 256,
            window: WindowFunction::BlackmanHarris2,
        };
        let resampler = SincFixedIn::<f32>::new(ratio, 2.0, params, RESAMPLE_CHUNK_FRAMES, 1)
            .context("failed to create rubato resampler")?;
        let chunk_size = resampler.input_frames_next();
        let delay_remaining = resampler.output_delay();

        Ok(Self {
            resampler,
            ratio,
            channels: channels as usize,
            chunk_size,
            pending: Vec::with_capacity(chunk_size * 2),
            delay_remaining,
            input_frames: 0,
            emitted_frames: 0,
        })
    }

    /// Accepts interleaved `f32` at the source rate and returns the 16 kHz mono
    /// samples produced by this call. The result may be empty for small inputs.
    pub(crate) fn push_interleaved(&mut self, interleaved: &[f32]) -> Result<Vec<f32>> {
        if interleaved.is_empty() {
            return Ok(Vec::new());
        }
        self.input_frames += interleaved.len() / self.channels;
        downmix_into(&mut self.pending, interleaved, self.channels);

        let mut out = Vec::new();
        while self.pending.len() >= self.chunk_size {
            let chunk: Vec<f32> = self.pending.drain(..self.chunk_size).collect();
            self.process_chunk(chunk, &mut out)?;
        }
        self.discard_delay(&mut out);
        self.emitted_frames += out.len();
        Ok(out)
    }

    /// Flushes the buffered tail, padding the final partial chunk with silence.
    /// The result is trimmed to the exact expected length for the input seen.
    pub(crate) fn finish(&mut self) -> Result<Vec<f32>> {
        let expected_total = (self.input_frames as f64 * self.ratio) as usize;
        let mut out = Vec::new();

        if !self.pending.is_empty() {
            self.pending.resize(self.chunk_size, 0.0);
            let chunk = std::mem::take(&mut self.pending);
            self.process_chunk(chunk, &mut out)?;
            self.discard_delay(&mut out);
        }

        // The filter delay consumed the first samples, so top up with silence
        // until the expected length is reachable. Bounded: delay is < 1 chunk.
        for _ in 0..4 {
            if self.emitted_frames + out.len() >= expected_total {
                break;
            }
            self.process_chunk(vec![0.0; self.chunk_size], &mut out)?;
            self.discard_delay(&mut out);
        }

        let keep = expected_total.saturating_sub(self.emitted_frames);
        out.truncate(keep);
        self.emitted_frames += out.len();
        Ok(out)
    }

    fn process_chunk(&mut self, chunk: Vec<f32>, out: &mut Vec<f32>) -> Result<()> {
        let mut produced = self
            .resampler
            .process(&[chunk], None)
            .context("rubato resample failed")?;
        out.append(&mut produced[0]);
        Ok(())
    }

    /// Drops the sinc filter's warm-up samples from the front of the stream.
    fn discard_delay(&mut self, out: &mut Vec<f32>) {
        if self.delay_remaining == 0 {
            return;
        }
        let drop = self.delay_remaining.min(out.len());
        out.drain(..drop);
        self.delay_remaining -= drop;
    }
}

/// Averages `channels`-interleaved samples into mono, appending to `out`.
fn downmix_into(out: &mut Vec<f32>, interleaved: &[f32], channels: usize) {
    if channels == 1 {
        out.extend_from_slice(interleaved);
        return;
    }
    out.reserve(interleaved.len() / channels);
    for frame in interleaved.chunks_exact(channels) {
        let sum: f32 = frame.iter().sum();
        out.push(sum / channels as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_should_average_stereo_frames() {
        let mut out = Vec::new();
        downmix_into(&mut out, &[1.0, -1.0, 0.5, 0.5], 2);

        assert_eq!(out, vec![0.0, 0.5]);
    }

    #[test]
    fn downmix_should_pass_mono_through() {
        let mut out = Vec::new();
        downmix_into(&mut out, &[0.1, 0.2, 0.3], 1);

        assert_eq!(out, vec![0.1, 0.2, 0.3]);
    }

    #[test]
    fn downmix_should_ignore_partial_frames() {
        let mut out = Vec::new();
        downmix_into(&mut out, &[0.5, 0.5, 0.9], 2);

        assert_eq!(out, vec![0.5]);
    }

    #[test]
    fn push_should_resample_48k_stereo_to_16k_mono_at_finish() {
        let frames = 4_800; // 0.1 s at 48 kHz
        let mut interleaved = Vec::with_capacity(frames * 2);
        for _ in 0..frames {
            interleaved.push(0.25);
            interleaved.push(0.25);
        }
        let mut resampler = StreamResampler::new(48_000, 2).unwrap();

        let mut out = resampler.push_interleaved(&interleaved).unwrap();
        out.extend(resampler.finish().unwrap());

        assert_eq!(out.len(), 1_600);
        assert!((out[0] - 0.25).abs() < 1e-4);
    }

    #[test]
    fn push_should_keep_16k_mono_length() {
        let input = vec![0.1; 1_600];
        let mut resampler = StreamResampler::new(16_000, 1).unwrap();

        let mut out = resampler.push_interleaved(&input).unwrap();
        out.extend(resampler.finish().unwrap());

        assert_eq!(out.len(), 1_600);
        assert!((out[0] - 0.1).abs() < 1e-4);
    }

    #[test]
    fn finish_without_input_should_return_nothing() {
        let mut resampler = StreamResampler::new(48_000, 2).unwrap();

        assert!(resampler.finish().unwrap().is_empty());
    }

    #[test]
    fn new_should_reject_zero_sample_rate() {
        let err = StreamResampler::new(0, 2).err().unwrap();

        assert_eq!(
            err.to_string(),
            "cannot resample audio with a sample rate of 0"
        );
    }

    #[test]
    fn new_should_reject_zero_channels() {
        let err = StreamResampler::new(48_000, 0).err().unwrap();

        assert_eq!(err.to_string(), "cannot resample audio with 0 channels");
    }
}
