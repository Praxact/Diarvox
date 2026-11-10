//! Batch transcription of a stopped meeting.
//!
//! Both spools are read once, transcribed channel by channel, merged, and
//! written to history. Spools and every temp WAV are removed on success,
//! error, and cancel (TASK-017 / DEC-004); there is no keep-audio path.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::history::{self, HistoryEntry};
use crate::meeting::merge::{self, ChannelTranscript, MergeOptions};
use crate::meeting::session::MeetingRecording;
use crate::meeting::spool;
use crate::nemotron;
use crate::now_unix_ms;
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

    on_status("transcribing", None);
    let provider = whisper::provider_for(&config.provider, &config.model, config.use_gpu)?;
    let mic = transcribe_channel(
        provider.as_ref(),
        &mic_samples,
        config.initial_prompt.as_deref(),
    )?;
    let mut system = transcribe_channel(
        provider.as_ref(),
        &system_samples,
        config.initial_prompt.as_deref(),
    )?;

    let label_error =
        if config.speakers == MeetingSpeakerMode::Diarized && !system.segments.is_empty() {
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
    append_history(&merged, audio_secs, latency_ms, config);

    Ok(PipelineOutcome {
        transcript: merged.text,
        segments: merged.segments,
        audio_secs,
        latency_ms,
        channel_count: merged.channel_count,
        speaker_count: merged.speaker_count,
        label_error,
    })
}

/// Chunked transcription for one channel. A provider that cannot return
/// segment times clears the segment list so the merge falls back to two
/// ordered sections rather than inventing a partial timeline.
fn transcribe_channel(
    provider: &dyn WhisperProvider,
    samples: &[f32],
    prompt: Option<&str>,
) -> Result<ChannelTranscript> {
    let chunks = workspace::chunk_samples(samples, workspace::CHUNK_SECS);
    let mut parts = Vec::with_capacity(chunks.len());
    let mut segments = Vec::new();
    let mut all_timestamped = true;

    for (index, chunk) in chunks.iter().enumerate() {
        match provider.transcribe_segments(chunk, None, prompt)? {
            Some((part, mut chunk_segments)) => {
                let offset = index as f32 * workspace::CHUNK_SECS as f32;
                for segment in chunk_segments.iter_mut() {
                    segment.start_secs += offset;
                    segment.end_secs += offset;
                }
                parts.push(part);
                segments.extend(chunk_segments);
            }
            None => {
                all_timestamped = false;
                parts.push(provider.transcribe(chunk, None, prompt)?);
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
) {
    let entry = HistoryEntry {
        at_unix_ms: now_unix_ms(),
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
    };
    if let Err(error) = history::append(entry) {
        eprintln!("meeting: history append failed: {error:#}");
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
        let config = PipelineConfig {
            provider: "local".into(),
            model: "unused".into(),
            initial_prompt: None,
            use_gpu: false,
            speakers: MeetingSpeakerMode::Diarized,
            echo_gate: false,
            echo_threshold: 0.02,
            consent_ack: false,
        };

        let result = run(recording, &config, |_, _| {});

        assert!(result.is_err());
        assert!(!dir.join("meeting-mic.pcm").exists());
        assert!(!dir.exists());
    }
}
