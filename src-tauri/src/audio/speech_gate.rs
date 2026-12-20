//! Shared frame-level speech-presence gate and speech-region splitter for
//! pre-transcription silence checks. The gate runs on raw 16 kHz mono samples
//! before peak normalization, so low-level room noise is not amplified into
//! apparent speech and long silence does not dilute a short speech region.

/// Minimum input length and active-frame signal required by the gate:
/// 0.1 seconds at 16 kHz.
pub(crate) const MIN_SPEECH_SAMPLES: usize = 1_600;

/// Frame RMS below or at this value counts as silence.
pub(crate) const SILENCE_RMS_THRESHOLD: f32 = 0.01;

/// Frame size for speech detection and region splitting: 30 ms at 16 kHz.
const SPEECH_FRAME_SAMPLES: usize = 480;

/// Keep a little audio around each detected speech region.
const SPEECH_PADDING_SAMPLES: usize = 4_000;

/// Split a chunk when silence between active frames exceeds 2 seconds.
const SPEECH_SPLIT_GAP_SAMPLES: usize = 32_000;

const SAMPLE_RATE_HZ: f32 = 16_000.0;

fn is_valid_input(samples: &[f32]) -> bool {
    samples.len() >= MIN_SPEECH_SAMPLES && samples.iter().all(|sample| sample.is_finite())
}

fn frame_has_speech(frame: &[f32]) -> bool {
    super::rms_level(frame) > SILENCE_RMS_THRESHOLD
}

/// Returns true when `samples` contain at least 0.1 seconds of active 30 ms frames.
pub(crate) fn contains_speech(samples: &[f32]) -> bool {
    if !is_valid_input(samples) {
        return false;
    }
    let mut active_samples = 0usize;
    for frame in samples.chunks(SPEECH_FRAME_SAMPLES) {
        if frame_has_speech(frame) {
            active_samples += frame.len();
            if active_samples >= MIN_SPEECH_SAMPLES {
                return true;
            }
        }
    }
    false
}

/// A speech-bearing slice of a chunk, with its offset inside that chunk.
#[derive(Debug)]
pub(crate) struct SpeechRegion<'a> {
    pub(crate) start_secs: f32,
    pub(crate) samples: &'a [f32],
}

/// Splits a chunk around long silent stretches. Leading and trailing silence
/// are trimmed to a short pad, and internal gaps longer than two seconds
/// become separate regions. Timestamps stay relative to the original chunk so
/// callers can add the chunk offset unchanged.
pub(crate) fn speech_regions(samples: &[f32]) -> Vec<SpeechRegion<'_>> {
    if !is_valid_input(samples) {
        return Vec::new();
    }
    let mut regions = Vec::new();
    let mut current: Option<(usize, usize)> = None;
    let mut active_samples = 0usize;
    for (index, frame) in samples.chunks(SPEECH_FRAME_SAMPLES).enumerate() {
        if !frame_has_speech(frame) {
            continue;
        }
        active_samples += frame.len();
        let frame_start = index * SPEECH_FRAME_SAMPLES;
        let frame_end = frame_start + frame.len();
        match current {
            Some((start, end)) if frame_start.saturating_sub(end) > SPEECH_SPLIT_GAP_SAMPLES => {
                regions.push(padded_region(samples, start, end));
                current = Some((frame_start, frame_end));
            }
            Some((start, _)) => current = Some((start, frame_end)),
            None => current = Some((frame_start, frame_end)),
        }
    }
    if active_samples < MIN_SPEECH_SAMPLES {
        return Vec::new();
    }
    if let Some((start, end)) = current {
        regions.push(padded_region(samples, start, end));
    }
    regions
}

fn padded_region(samples: &[f32], start: usize, end: usize) -> SpeechRegion<'_> {
    let start = start.saturating_sub(SPEECH_PADDING_SAMPLES);
    let end = (end + SPEECH_PADDING_SAMPLES).min(samples.len());
    SpeechRegion {
        start_secs: start as f32 / SAMPLE_RATE_HZ,
        samples: &samples[start..end],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_speech_should_reject_empty_and_short_audio() {
        assert!(!contains_speech(&[]));
        assert!(!contains_speech(&vec![0.1; MIN_SPEECH_SAMPLES - 1]));
    }

    #[test]
    fn contains_speech_should_reject_digital_silence_and_low_noise() {
        assert!(!contains_speech(&vec![0.0; MIN_SPEECH_SAMPLES]));
        assert!(!contains_speech(&vec![0.001; MIN_SPEECH_SAMPLES]));
    }

    #[test]
    fn contains_speech_should_accept_audible_signal() {
        assert!(contains_speech(&vec![0.1; MIN_SPEECH_SAMPLES]));
    }

    #[test]
    fn contains_speech_should_reject_non_finite_samples() {
        let mut samples = vec![0.1; MIN_SPEECH_SAMPLES];
        samples[0] = f32::NAN;
        assert!(!contains_speech(&samples));
        assert!(speech_regions(&samples).is_empty());
    }

    #[test]
    fn contains_speech_should_accept_sparse_speech_in_long_chunk() {
        let mut samples = vec![0.0; 16_000 * 30];
        let speech_start = 300 * SPEECH_FRAME_SAMPLES;
        let speech_samples = 20 * SPEECH_FRAME_SAMPLES;
        samples[speech_start..speech_start + speech_samples].fill(0.05);

        assert!(crate::audio::rms_level(&samples) <= SILENCE_RMS_THRESHOLD);
        assert!(contains_speech(&samples));
    }

    #[test]
    fn contains_speech_should_reject_isolated_single_frame_burst() {
        let mut samples = vec![0.0; 16_000 * 10];
        let burst_start = 50 * SPEECH_FRAME_SAMPLES;
        samples[burst_start..burst_start + SPEECH_FRAME_SAMPLES].fill(0.5);

        assert!(!contains_speech(&samples));
        assert!(speech_regions(&samples).is_empty());
    }

    fn fill_frames(samples: &mut [f32], start_frame: usize, end_frame: usize) {
        samples[start_frame * SPEECH_FRAME_SAMPLES..end_frame * SPEECH_FRAME_SAMPLES].fill(0.1);
    }

    #[test]
    fn speech_regions_should_trim_long_silent_edges() {
        let mut samples = vec![0.0; 16_000 * 10];
        fill_frames(&mut samples, 100, 200);

        let regions = speech_regions(&samples);

        assert_eq!(regions.len(), 1);
        assert!((regions[0].start_secs - 2.75).abs() < f32::EPSILON);
        assert_eq!(
            regions[0].samples.len(),
            100 * SPEECH_FRAME_SAMPLES + 2 * SPEECH_PADDING_SAMPLES
        );
        assert!(contains_speech(regions[0].samples));
    }

    #[test]
    fn speech_regions_should_split_around_long_internal_silence() {
        let mut samples = vec![0.0; 16_000 * 10];
        fill_frames(&mut samples, 20, 40);
        fill_frames(&mut samples, 150, 170);

        let regions = speech_regions(&samples);

        assert_eq!(regions.len(), 2);
        assert!((regions[0].start_secs - 0.35).abs() < f32::EPSILON);
        assert!((regions[1].start_secs - 4.25).abs() < f32::EPSILON);
    }

    #[test]
    fn speech_regions_should_merge_across_short_pauses() {
        let mut samples = vec![0.0; 16_000 * 10];
        fill_frames(&mut samples, 20, 40);
        fill_frames(&mut samples, 45, 65);

        let regions = speech_regions(&samples);

        assert_eq!(regions.len(), 1);
        assert_eq!(
            regions[0].samples.len(),
            45 * SPEECH_FRAME_SAMPLES + 2 * SPEECH_PADDING_SAMPLES
        );
    }

    #[test]
    fn speech_regions_should_detect_sparse_speech_in_long_chunk() {
        let mut samples = vec![0.0; 16_000 * 30];
        let speech_start = 300 * SPEECH_FRAME_SAMPLES;
        let speech_samples = 20 * SPEECH_FRAME_SAMPLES;
        samples[speech_start..speech_start + speech_samples].fill(0.05);

        let regions = speech_regions(&samples);

        assert_eq!(regions.len(), 1);
        let expected_start = (speech_start - SPEECH_PADDING_SAMPLES) as f32 / SAMPLE_RATE_HZ;
        assert!((regions[0].start_secs - expected_start).abs() < f32::EPSILON);
        assert_eq!(
            regions[0].samples.len(),
            speech_samples + 2 * SPEECH_PADDING_SAMPLES
        );
        assert!(contains_speech(regions[0].samples));
    }
}
