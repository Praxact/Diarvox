//! Channel merge, label mapping, and the echo gate.
//!
//! Pure functions: take per-channel transcript segments and produce the
//! labelled, time-ordered transcript. Local providers carry segment times, so
//! both channels interleave chronologically. Cloud providers return text only,
//! so the fallback emits two ordered sections instead (TASK-012).

use std::collections::HashSet;

use crate::nemotron;
use crate::nemotron::SpeakerSegment;
use crate::settings::MeetingSpeakerMode;
use crate::whisper::WhisperSegment;

pub(crate) const MIC_LABEL: &str = "You";
pub(crate) const PARTICIPANT_LABEL: &str = "Participant";
pub(crate) const SYSTEM_SECTION_LABEL: &str = "Participants";

/// One transcript line with its channel label and time range.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LabelledSegment {
    pub start_secs: f32,
    pub end_secs: f32,
    /// `You`, `Speaker N`, `Participant`, or empty when the diarizer could not
    /// place the segment.
    pub speaker: String,
    pub text: String,
}

/// One channel's transcription. `segments` is empty when the provider could
/// not supply timestamps; `speakers` is only populated for the system channel.
#[derive(Debug, Default)]
pub(crate) struct ChannelTranscript {
    pub text: String,
    pub segments: Vec<WhisperSegment>,
    pub speakers: Vec<SpeakerSegment>,
}

/// Everything the merge needs beyond the two channels.
pub(crate) struct MergeOptions<'a> {
    pub speakers: MeetingSpeakerMode,
    pub echo_gate: bool,
    pub echo_threshold: f32,
    pub system_samples: &'a [f32],
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MergedTranscript {
    pub text: String,
    /// Empty for the text-only fallback, which has no trustworthy times.
    pub segments: Vec<LabelledSegment>,
    pub channel_count: usize,
    pub speaker_count: usize,
}

/// Maps timestamped mic segments to `You` labels.
pub(crate) fn label_mic(segments: &[WhisperSegment]) -> Vec<LabelledSegment> {
    segments
        .iter()
        .map(|seg| LabelledSegment {
            start_secs: seg.start_secs,
            end_secs: seg.end_secs,
            speaker: MIC_LABEL.to_string(),
            text: seg.text.clone(),
        })
        .collect()
}

/// Maps timestamped system segments to `Speaker N` labels using the same
/// largest-overlap rule as the workspace labeling pass. Participant mode skips
/// that lookup entirely and labels every remote segment identically.
pub(crate) fn label_system(
    segments: &[WhisperSegment],
    speakers: &[SpeakerSegment],
    mode: MeetingSpeakerMode,
) -> Vec<LabelledSegment> {
    segments
        .iter()
        .map(|seg| LabelledSegment {
            start_secs: seg.start_secs,
            end_secs: seg.end_secs,
            speaker: match mode {
                MeetingSpeakerMode::Participant => PARTICIPANT_LABEL.to_string(),
                MeetingSpeakerMode::Diarized => nemotron::best_speaker(seg, speakers)
                    .map(|id| format!("Speaker {id}"))
                    .unwrap_or_default(),
            },
            text: seg.text.clone(),
        })
        .collect()
}

/// Merges two timestamped channels chronologically. Equal start times keep
/// the mic segment first so a local speaker's interjection stays ahead of the
/// remote line it interrupted.
pub(crate) fn merge_by_time(
    mic: Vec<LabelledSegment>,
    system: Vec<LabelledSegment>,
) -> Vec<LabelledSegment> {
    let mut merged = Vec::with_capacity(mic.len() + system.len());
    let mut mic = mic.into_iter().peekable();
    let mut system = system.into_iter().peekable();
    loop {
        let mic_start = mic.peek().map(|segment| segment.start_secs);
        let system_start = system.peek().map(|segment| segment.start_secs);
        match (mic_start, system_start) {
            (Some(m), Some(s)) if m <= s => merged.extend(mic.next()),
            (Some(_), Some(_)) => merged.extend(system.next()),
            (Some(_), None) => merged.extend(mic.next()),
            (None, Some(_)) => merged.extend(system.next()),
            (None, None) => break,
        }
    }
    merged
}

/// Drops mic segments that overlap a system segment while the system signal
/// in that overlap is above `threshold`. The spools stay untouched, so the
/// final transcript remains auditable from the raw capture (TASK-013).
pub(crate) fn gate_echo(
    mic: Vec<LabelledSegment>,
    system: &[WhisperSegment],
    system_samples: &[f32],
    threshold: f32,
) -> Vec<LabelledSegment> {
    mic.into_iter()
        .filter(|segment| {
            !system.iter().any(|remote| {
                let start = segment.start_secs.max(remote.start_secs);
                let end = segment.end_secs.min(remote.end_secs);
                end > start && rms_in_window(system_samples, start, end) > threshold
            })
        })
        .collect()
}

/// RMS of `samples` over `[start_secs, end_secs)`; 0.0 outside the buffer.
pub(crate) fn rms_in_window(samples: &[f32], start_secs: f32, end_secs: f32) -> f32 {
    if samples.is_empty() || end_secs <= start_secs {
        return 0.0;
    }
    let rate = super::SAMPLE_RATE as f32;
    let start = (start_secs.max(0.0) * rate) as usize;
    let end = ((end_secs.max(0.0) * rate) as usize).min(samples.len());
    if start >= end {
        return 0.0;
    }
    let window = &samples[start..end];
    (window.iter().map(|sample| sample * sample).sum::<f32>() / window.len() as f32).sqrt()
}

/// Renders labelled segments one per line. Every mode labels the lines, so the
/// prefix is emitted whenever the segment has a speaker.
pub(crate) fn render(segments: &[LabelledSegment]) -> String {
    segments
        .iter()
        .filter_map(|segment| {
            let text = segment.text.trim();
            if text.is_empty() {
                return None;
            }
            Some(if segment.speaker.is_empty() {
                text.to_string()
            } else {
                format!("{}: {text}", segment.speaker)
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Text-only fallback: two ordered sections instead of a fake chronological
/// merge. Used whenever either provider returned no segment times.
pub(crate) fn sections(mic_text: &str, system_text: &str) -> String {
    let mic = mic_text.trim();
    let system = system_text.trim();
    let mut blocks = Vec::new();
    if !mic.is_empty() {
        blocks.push(format!("{MIC_LABEL}:\n{mic}"));
    }
    if !system.is_empty() {
        blocks.push(format!("{SYSTEM_SECTION_LABEL}:\n{system}"));
    }
    blocks.join("\n\n")
}

/// Merges both channels and returns the rendered transcript plus the counts
/// the history entry records.
pub(crate) fn merge(
    mic: ChannelTranscript,
    system: ChannelTranscript,
    options: MergeOptions<'_>,
) -> MergedTranscript {
    let has_timestamps = !mic.segments.is_empty() && !system.segments.is_empty();
    let (text, segments) = if has_timestamps {
        let mut mic_segments = label_mic(&mic.segments);
        if options.echo_gate {
            mic_segments = gate_echo(
                mic_segments,
                &system.segments,
                options.system_samples,
                options.echo_threshold,
            );
        }
        let system_segments = label_system(&system.segments, &system.speakers, options.speakers);
        let merged = merge_by_time(mic_segments, system_segments);
        (render(&merged), merged)
    } else {
        (sections(&mic.text, &system.text), Vec::new())
    };

    let channel_count =
        usize::from(!mic.text.trim().is_empty()) + usize::from(!system.text.trim().is_empty());
    // Participant mode never separates voices, so reporting a speaker count
    // would overstate what the transcript actually knows.
    let speaker_count = match options.speakers {
        MeetingSpeakerMode::Participant => 0,
        MeetingSpeakerMode::Diarized if segments.is_empty() => channel_count,
        MeetingSpeakerMode::Diarized => segments
            .iter()
            .map(|segment| segment.speaker.as_str())
            .filter(|speaker| !speaker.is_empty())
            .collect::<HashSet<_>>()
            .len(),
    };

    MergedTranscript {
        text,
        segments,
        channel_count,
        speaker_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(start: f32, end: f32, text: &str) -> WhisperSegment {
        WhisperSegment {
            start_secs: start,
            end_secs: end,
            text: text.to_string(),
        }
    }

    fn labelled(start: f32, end: f32, speaker: &str, text: &str) -> LabelledSegment {
        LabelledSegment {
            start_secs: start,
            end_secs: end,
            speaker: speaker.to_string(),
            text: text.to_string(),
        }
    }

    fn channel(text: &str, segments: Vec<WhisperSegment>) -> ChannelTranscript {
        ChannelTranscript {
            text: text.to_string(),
            segments,
            speakers: Vec::new(),
        }
    }

    #[test]
    fn merge_should_order_segments_chronologically() {
        let mic = vec![labelled(0.0, 1.0, MIC_LABEL, "hello")];
        let system = vec![
            labelled(0.5, 1.5, "Speaker 1", "hi there"),
            labelled(2.0, 3.0, "Speaker 1", "welcome"),
        ];

        let merged = merge_by_time(mic, system);

        let texts: Vec<&str> = merged.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["hello", "hi there", "welcome"]);
    }

    #[test]
    fn merge_should_put_mic_first_on_equal_timestamps() {
        let mic = vec![labelled(1.0, 2.0, MIC_LABEL, "mine")];
        let system = vec![labelled(1.0, 2.0, "Speaker 1", "theirs")];

        let merged = merge_by_time(mic, system);

        assert_eq!(merged[0].speaker, MIC_LABEL);
        assert_eq!(merged[1].speaker, "Speaker 1");
    }

    #[test]
    fn timestamped_channels_should_render_labels_and_times() {
        let mut system = channel("remote", vec![seg(0.0, 1.0, "remote")]);
        system.speakers = vec![SpeakerSegment {
            start: 0.0,
            end: 1.0,
            speaker: 1,
        }];
        let mic = channel("local", vec![seg(1.0, 2.0, "local")]);

        let merged = merge(
            mic,
            system,
            MergeOptions {
                speakers: MeetingSpeakerMode::Diarized,
                echo_gate: false,
                echo_threshold: 0.02,
                system_samples: &[],
            },
        );

        assert_eq!(merged.text, "Speaker 1: remote\nYou: local");
        assert_eq!(merged.channel_count, 2);
        assert_eq!(merged.speaker_count, 2);
    }

    #[test]
    fn cloud_fallback_should_emit_two_ordered_sections() {
        let merged = merge(
            channel("local words", Vec::new()),
            channel("remote words", Vec::new()),
            MergeOptions {
                speakers: MeetingSpeakerMode::Diarized,
                echo_gate: true,
                echo_threshold: 0.02,
                system_samples: &[],
            },
        );

        assert_eq!(
            merged.text,
            "You:\nlocal words\n\nParticipants:\nremote words"
        );
        assert!(merged.segments.is_empty());
        assert_eq!(merged.channel_count, 2);
        assert_eq!(merged.speaker_count, 2);
    }

    #[test]
    fn echo_gate_should_drop_loud_overlapping_mic_segments() {
        let rate = super::super::SAMPLE_RATE as usize;
        let mut system_samples = vec![0.0; rate * 3];
        // Loud remote speech from 0.5s to 1.5s.
        for sample in &mut system_samples[rate / 2..rate * 3 / 2] {
            *sample = 0.5;
        }
        let mic = vec![
            labelled(0.8, 1.2, MIC_LABEL, "echo"),
            labelled(2.0, 2.5, MIC_LABEL, "genuine"),
        ];

        let kept = gate_echo(mic, &[seg(0.5, 1.5, "remote")], &system_samples, 0.02);

        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].text, "genuine");
    }

    #[test]
    fn echo_gate_should_keep_overlap_when_system_is_quiet() {
        let mic = vec![labelled(0.8, 1.2, MIC_LABEL, "genuine")];

        let kept = gate_echo(mic, &[seg(0.5, 1.5, "remote")], &[0.0; 32_000], 0.02);

        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn rms_in_window_should_measure_only_the_requested_window() {
        let mut samples = vec![0.0; 32_000];
        for sample in &mut samples[16_000..32_000] {
            *sample = 1.0;
        }

        assert_eq!(rms_in_window(&samples, 0.0, 1.0), 0.0);
        assert!((rms_in_window(&samples, 1.0, 2.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn participant_mode_should_label_every_remote_segment_and_report_no_speakers() {
        let merged = merge(
            ChannelTranscript {
                text: "hello".into(),
                segments: vec![seg(1.0, 2.0, "hello")],
                speakers: Vec::new(),
            },
            ChannelTranscript {
                text: "hi".into(),
                segments: vec![seg(0.0, 1.0, "hi")],
                speakers: Vec::new(),
            },
            MergeOptions {
                speakers: MeetingSpeakerMode::Participant,
                echo_gate: false,
                echo_threshold: 0.02,
                system_samples: &[],
            },
        );

        assert_eq!(merged.text, "Participant: hi\nYou: hello");
        assert_eq!(merged.speaker_count, 0);
        assert_eq!(merged.channel_count, 2);
    }

    #[test]
    fn participant_mode_should_keep_section_headings_for_text_only_providers() {
        let merged = merge(
            channel("local words", Vec::new()),
            channel("remote words", Vec::new()),
            MergeOptions {
                speakers: MeetingSpeakerMode::Participant,
                echo_gate: false,
                echo_threshold: 0.02,
                system_samples: &[],
            },
        );

        assert_eq!(
            merged.text,
            "You:\nlocal words\n\nParticipants:\nremote words"
        );
        assert_eq!(merged.speaker_count, 0);
    }
}
