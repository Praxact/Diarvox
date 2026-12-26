//! Batch transcription of a stopped meeting.
//!
//! Both spools are read once, transcribed channel by channel, merged, and
//! written to history. When the user opted to keep audio, a stereo WAV is
//! saved before transcription starts. Raw spools and every temp WAV are
//! removed on success, error, and cancel.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::audio;
use crate::history::{self, HistoryEntry};
use crate::meeting::merge::{self, ChannelTranscript, MergeOptions};
use crate::meeting::session::MeetingRecording;
use crate::meeting::spool;
use crate::nemotron;
use crate::now_unix_ms;
use crate::recordings::{self, SavedRecording};
use crate::settings::MeetingSpeakerMode;
use crate::temp_guard::remove_on_drop;
use crate::whisper;
use crate::whisper::WhisperProvider;
use crate::workspace;

/// Everything the batch job needs that comes from settings.
pub(crate) struct PipelineConfig {
    pub provider: String,
    pub model: String,
    pub initial_prompt: Option<String>,
    pub use_gpu: bool,
    pub speakers: MeetingSpeakerMode,
    pub echo_gate: bool,
    pub echo_threshold: f32,
    pub consent_ack: bool,
    pub keep_audio: bool,
}

/// What the meeting page and the history entry receive.
pub(crate) struct PipelineOutcome {
    pub transcript: String,
    pub segments: Vec<merge::LabelledSegment>,
    pub audio_secs: f32,
    pub latency_ms: u64,
    pub channel_count: usize,
    pub speaker_count: usize,
    pub label_error: Option<String>,
    pub recording: Option<SavedRecording>,
    pub recording_error: Option<String>,
}

/// Transcribes both channels and returns the merged transcript. `on_status`
/// receives `transcribing`, `labeling`, and `merging`; the command wrapper
/// owns the terminal `done` / `error` transitions.
pub(crate) fn run(
    recording: MeetingRecording,
    config: &PipelineConfig,
    mut on_status: impl FnMut(&str, Option<&str>),
) -> Result<PipelineOutcome> {
    // Drop guard first: every early return below still deletes the spools and
    // the now-empty spool directory.
    let _cleanup = SpoolCleanup::new(&recording);
    let started = Instant::now();

    let system_samples = spool::read_samples(&recording.system_path)
        .context("failed to read the system-channel spool")?;
    let mic_samples =
        spool::read_samples(&recording.mic_path).context("failed to read the mic-channel spool")?;
    let audio_secs = mic_samples.len().max(system_samples.len()) as f32 / super::SAMPLE_RATE as f32;
    let (recording, recording_error) = save_kept_audio(config.keep_audio, || {
        recordings::save_meeting_wav(&system_samples, &mic_samples)
    });

    on_status("transcribing", None);
    let provider = whisper::provider_for(&config.provider, &config.model, config.use_gpu)?;
    let request_segments = workspace::should_request_segments(
        &config.provider,
        config.speakers == MeetingSpeakerMode::Diarized,
    );
    let mic = transcribe_channel(
        provider.as_ref(),
        &mic_samples,
        config.initial_prompt.as_deref(),
        request_segments,
    )?;
    let mut system = transcribe_channel(
        provider.as_ref(),
        &system_samples,
        config.initial_prompt.as_deref(),
        request_segments,
    )?;

    let label_error = if config.speakers == MeetingSpeakerMode::Diarized {
        if let Some(error) = meeting_label_error(&system) {
            Some(error)
        } else if !system.segments.is_empty() {
            on_status("labeling", None);
            match diarize(&system_samples, audio_secs) {
                Ok(speakers) => {
                    system.speakers = speakers;
                    None
                }
                Err(error) => {
                    eprintln!("meeting: speaker labels unavailable: {error:#}");
                    Some(error.to_string())
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    on_status("merging", None);
    let merged = merge::merge(
        mic,
        system,
        MergeOptions {
            speakers: config.speakers,
            echo_gate: config.echo_gate,
            echo_threshold: config.echo_threshold,
            system_samples: &system_samples,
        },
    );

    let latency_ms = started.elapsed().as_millis() as u64;
    append_history(
        &merged,
        audio_secs,
        latency_ms,
        config,
        recording.as_ref().map(|saved| saved.id.as_str()),
    );

    Ok(PipelineOutcome {
        transcript: merged.text,
        segments: merged.segments,
        audio_secs,
        latency_ms,
        channel_count: merged.channel_count,
        speaker_count: merged.speaker_count,
        label_error,
        recording,
        recording_error,
    })
}

/// Saves kept audio without letting a storage failure discard the transcript.
fn save_kept_audio(
    keep_audio: bool,
    save: impl FnOnce() -> Result<SavedRecording>,
) -> (Option<SavedRecording>, Option<String>) {
    if !keep_audio {
        return (None, None);
    }
    match save() {
        Ok(recording) => (Some(recording), None),
        Err(error) => {
            eprintln!("meeting: failed to keep audio: {error:#}");
            (
                None,
                Some(format!("Could not save meeting audio: {error:#}")),
            )
        }
    }
}

/// Chunked transcription for one channel. A provider that cannot return
/// segment times clears the segment list so the merge falls back to two
/// ordered sections rather than inventing a partial timeline.
fn transcribe_channel(
    provider: &dyn WhisperProvider,
    samples: &[f32],
    prompt: Option<&str>,
    request_segments: bool,
) -> Result<ChannelTranscript> {
    let chunks = workspace::chunk_samples(samples, workspace::CHUNK_SECS);
    let mut parts = Vec::with_capacity(chunks.len());
    let mut segments = Vec::new();
    let mut all_timestamped = true;

    for (index, chunk) in chunks.iter().enumerate() {
        for region in audio::speech_regions(chunk) {
            if !request_segments {
                parts.push(whisper::transcribe_if_speech(
                    provider,
                    region.samples,
                    None,
                    prompt,
                )?);
                continue;
            }
            match whisper::transcribe_segments_if_speech(provider, region.samples, None, prompt)? {
                Some((part, mut chunk_segments)) => {
                    let offset = index as f32 * workspace::CHUNK_SECS as f32 + region.start_secs;
                    for segment in chunk_segments.iter_mut() {
                        segment.start_secs += offset;
                        segment.end_secs += offset;
                    }
                    parts.push(part);
                    segments.extend(chunk_segments);
                }
                None => {
                    all_timestamped = false;
                    parts.push(whisper::transcribe_if_speech(
                        provider,
                        region.samples,
                        None,
                        prompt,
                    )?);
                }
            }
        }
    }

    Ok(ChannelTranscript {
        text: workspace::join_transcripts(&parts),
        segments: if all_timestamped {
            segments
        } else {
            Vec::new()
        },
        speakers: Vec::new(),
    })
}

/// Diarized mode without timestamped segments yields an explicit error
/// instead of silently returning an unlabeled transcript.
fn meeting_label_error(system: &ChannelTranscript) -> Option<String> {
    if system.text.is_empty() {
        return None;
    }
    workspace::speaker_labels_error(&system.segments, true)
}

/// Diarizes the system channel through a temp WAV; the guard deletes it even
/// when the sidecar fails.
fn diarize(samples: &[f32], audio_secs: f32) -> Result<Vec<nemotron::SpeakerSegment>> {
    let wav = whisper::write_temp_wav_16k(samples)?;
    let _guard = remove_on_drop(wav.clone());
    nemotron::diarize_file(&wav, audio_secs)
}

fn append_history(
    merged: &merge::MergedTranscript,
    audio_secs: f32,
    latency_ms: u64,
    config: &PipelineConfig,
    recording_id: Option<&str>,
) {
    let entry = build_history_entry(
        now_unix_ms(),
        merged,
        audio_secs,
        latency_ms,
        config,
        recording_id,
    );
    if let Err(error) = history::append(entry) {
        eprintln!("meeting: history append failed: {error:#}");
    }
}

fn build_history_entry(
    at_unix_ms: i64,
    merged: &merge::MergedTranscript,
    audio_secs: f32,
    latency_ms: u64,
    config: &PipelineConfig,
    recording_id: Option<&str>,
) -> HistoryEntry {
    HistoryEntry {
        at_unix_ms,
        provider: config.provider.clone(),
        model: config.model.clone(),
        audio_secs,
        latency_ms,
        chars: merged.text.chars().count(),
        transcript: merged.text.clone(),
        ok: !merged.text.trim().is_empty(),
        source: "meeting".into(),
        channel_count: merged.channel_count,
        speaker_count: merged.speaker_count,
        consent_ack: config.consent_ack,
        recording_id: recording_id.map(str::to_string),
    }
}

/// Deletes both spools and the spool directory when the job leaves scope.
struct SpoolCleanup {
    system: PathBuf,
    mic: PathBuf,
    dir: Option<PathBuf>,
}

impl SpoolCleanup {
    fn new(recording: &MeetingRecording) -> Self {
        Self {
            system: recording.system_path.clone(),
            mic: recording.mic_path.clone(),
            dir: recording.system_path.parent().map(Path::to_path_buf),
        }
    }
}

impl Drop for SpoolCleanup {
    fn drop(&mut self) {
        let _ = spool::delete(&self.system);
        let _ = spool::delete(&self.mic);
        if let Some(dir) = &self.dir {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::spool::Spool;
    use crate::meeting::test_support::temp_dir;
    use std::sync::Mutex;

    fn config(keep_audio: bool) -> PipelineConfig {
        PipelineConfig {
            provider: "local".into(),
            model: "unused".into(),
            initial_prompt: None,
            use_gpu: false,
            speakers: MeetingSpeakerMode::Diarized,
            echo_gate: false,
            echo_threshold: 0.02,
            consent_ack: false,
            keep_audio,
        }
    }

    struct RegionRecordingProvider {
        calls: Mutex<Vec<usize>>,
    }

    impl WhisperProvider for RegionRecordingProvider {
        fn transcribe(
            &self,
            samples: &[f32],
            _language: Option<&str>,
            _prompt: Option<&str>,
        ) -> Result<String> {
            self.calls.lock().unwrap().push(samples.len());
            Ok("cloud".into())
        }

        fn transcribe_segments(
            &self,
            samples: &[f32],
            _language: Option<&str>,
            _prompt: Option<&str>,
        ) -> Result<Option<(String, Vec<whisper::WhisperSegment>)>> {
            self.calls.lock().unwrap().push(samples.len());
            Ok(Some((
                "segment".into(),
                vec![whisper::WhisperSegment {
                    start_secs: 0.0,
                    end_secs: 0.5,
                    text: "segment".into(),
                }],
            )))
        }
    }

    #[test]
    fn transcribe_channel_should_transcribe_sparse_speech_in_long_chunk() {
        let mut samples = vec![0.0_f32; 16_000 * 300];
        let speech_start = 30 * 16_000;
        let speech_samples = 100 * 480;
        samples[speech_start..speech_start + speech_samples].fill(0.02);
        assert!(crate::audio::rms_level(&samples) <= 0.01);
        let provider = RegionRecordingProvider {
            calls: Mutex::new(Vec::new()),
        };

        let result = transcribe_channel(&provider, &samples, None, true).unwrap();

        assert_eq!(result.segments.len(), 1);
        assert!((result.segments[0].start_secs - 29.75).abs() < f32::EPSILON);
        let calls = provider.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert!((calls[0] as f32 / 16_000.0 - 3.5).abs() < f32::EPSILON);
    }

    #[test]
    fn transcribe_channel_should_trim_silence_and_preserve_region_offsets() {
        let mut samples = vec![0.0_f32; 16_000 * 10];
        let frame = 480;
        samples[20 * frame..40 * frame].fill(0.1);
        samples[150 * frame..170 * frame].fill(0.1);
        let provider = RegionRecordingProvider {
            calls: Mutex::new(Vec::new()),
        };

        let result = transcribe_channel(&provider, &samples, None, true).unwrap();

        assert_eq!(result.segments.len(), 2);
        assert!((result.segments[0].start_secs - 0.35).abs() < f32::EPSILON);
        assert!((result.segments[1].start_secs - 4.25).abs() < f32::EPSILON);
        let calls = provider.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().all(|&len| len < samples.len()));
    }

    #[test]
    fn transcribe_channel_should_skip_segments_when_not_requested() {
        let samples = vec![0.1_f32; 16_000];
        let provider = RegionRecordingProvider {
            calls: Mutex::new(Vec::new()),
        };

        let result = transcribe_channel(&provider, &samples, None, false).unwrap();

        assert_eq!(result.text, "cloud");
        assert!(result.segments.is_empty());
        assert_eq!(provider.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn meeting_label_error_should_report_unavailable_segments_for_speech() {
        let system = ChannelTranscript {
            text: "remote speech".into(),
            segments: Vec::new(),
            speakers: Vec::new(),
        };

        let error = meeting_label_error(&system).expect("labels require segments");

        assert_eq!(error, whisper::SEGMENTS_REQUIRED_ERROR);
    }

    #[test]
    fn meeting_label_error_should_be_none_for_silent_system_channel() {
        let system = ChannelTranscript {
            text: String::new(),
            segments: Vec::new(),
            speakers: Vec::new(),
        };

        assert_eq!(meeting_label_error(&system), None);
    }

    #[test]
    fn spool_cleanup_should_delete_both_spools_and_the_directory() {
        let dir = temp_dir("pipeline", "cleanup");
        let system = Spool::create(&dir, "meeting-system").unwrap();
        let mic = Spool::create(&dir, "meeting-mic").unwrap();
        let recording = MeetingRecording {
            system_path: system.path().to_path_buf(),
            mic_path: mic.path().to_path_buf(),
            duration_secs: 1.0,
        };
        drop(system);
        drop(mic);

        {
            let _cleanup = SpoolCleanup::new(&recording);
            assert!(recording.system_path.exists());
            assert!(recording.mic_path.exists());
        }

        assert!(!recording.system_path.exists());
        assert!(!recording.mic_path.exists());
        assert!(!dir.exists());
    }

    #[test]
    fn pipeline_error_should_still_delete_the_remaining_spool() {
        let dir = temp_dir("pipeline", "error-cleanup");
        let mic = Spool::create(&dir, "meeting-mic").unwrap();
        let mic_path = mic.path().to_path_buf();
        drop(mic);
        let recording = MeetingRecording {
            system_path: dir.join("missing-system.pcm"),
            mic_path,
            duration_secs: 1.0,
        };
        let config = config(false);

        let result = run(recording, &config, |_, _| {});

        assert!(result.is_err());
        assert!(!dir.join("meeting-mic.pcm").exists());
        assert!(!dir.exists());
    }

    #[test]
    fn save_kept_audio_should_not_run_when_keep_audio_is_false() {
        let (recording, error) = save_kept_audio(false, || panic!("saver must not run"));

        assert!(recording.is_none());
        assert!(error.is_none());
    }

    #[test]
    fn save_kept_audio_should_return_saved_recording() {
        let expected = SavedRecording {
            id: "meeting-1-0".into(),
            path: "recordings/meeting-1-0.wav".into(),
            size_bytes: 44,
        };

        let (recording, error) = save_kept_audio(true, || Ok(expected.clone()));

        assert_eq!(recording, Some(expected));
        assert!(error.is_none());
    }

    #[test]
    fn save_kept_audio_should_report_failure_without_panicking() {
        let (recording, error) = save_kept_audio(true, || anyhow::bail!("simulated disk full"));

        assert!(recording.is_none());
        assert!(error.unwrap().contains("simulated disk full"));
    }

    #[test]
    fn history_entry_should_attach_recording_id_only_when_saved() {
        let merged = merge::MergedTranscript {
            text: "hello meeting".into(),
            segments: Vec::new(),
            channel_count: 2,
            speaker_count: 1,
        };

        let saved = build_history_entry(42, &merged, 3.0, 120, &config(true), Some("meeting-1-0"));
        let skipped = build_history_entry(42, &merged, 3.0, 120, &config(false), None);

        assert_eq!(saved.at_unix_ms, 42);
        assert_eq!(saved.source, "meeting");
        assert_eq!(saved.recording_id.as_deref(), Some("meeting-1-0"));
        assert!(skipped.recording_id.is_none());
    }
}
