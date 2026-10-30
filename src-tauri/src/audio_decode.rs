//! Decode audio files (wav/mp3/m4a/ogg/mp4/aac/flac) to 16kHz mono `f32` for Whisper.
//!
//! The Whisper input contract is 16kHz mono samples (`whisper::transcribe_via_cli`).
//! WAV goes through `hound`; everything else goes through `symphonia` (pure Rust,
//! no ffmpeg sidecar). Any input rate/channel layout is normalized with the same
//! `audio::resample_to_16k_mono` path the live mic capture uses.

use anyhow::{Context, Result};
use std::io::Cursor;
use std::path::Path;
use symphonia::core::audio::{AudioBuffer, AudioBufferRef, Signal};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::conv::IntoSample;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::sample::Sample;

use crate::audio::resample_to_16k_mono;

/// Whisper input rate — every decode output is normalized to this.
pub(crate) const TARGET_SAMPLE_RATE: u32 = 16000;

/// v1 allow-list (SEC-001). Extension match is ASCII case-insensitive.
/// mp4 relies on the isomp4 demuxer (audio track); video-only files error out.
const ALLOWED_EXTENSIONS: &[&str] = &["wav", "mp3", "m4a", "ogg", "mp4", "aac", "flac"];

/// v1 guard against multi-hundred-MB files over the pipeline (RISK-005).
pub(crate) const MAX_FILE_BYTES: u64 = 500 * 1024 * 1024;

/// True when the file extension is in the v1 allow-list.
pub(crate) fn extension_allowed(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ALLOWED_EXTENSIONS
                .iter()
                .any(|a| a.eq_ignore_ascii_case(ext))
        })
}

/// SEC-001 validation: exists, is a file, allowed extension, within size cap.
pub(crate) fn validate_audio_file(path: &Path) -> Result<()> {
    let meta = std::fs::metadata(path)
        .with_context(|| format!("audio file not found: {}", path.display()))?;
    if !meta.is_file() {
        anyhow::bail!("not a file: {}", path.display());
    }
    if !extension_allowed(path) {
        anyhow::bail!(
            "unsupported audio type '{}' — use one of: wav, mp3, m4a, ogg, mp4, aac, flac",
            path.extension().and_then(|e| e.to_str()).unwrap_or("?")
        );
    }
    if meta.len() > MAX_FILE_BYTES {
        anyhow::bail!(
            "audio file too large ({} MB, max {} MB): {}",
            meta.len() / (1024 * 1024),
            MAX_FILE_BYTES / (1024 * 1024),
            path.display()
        );
    }
    Ok(())
}

/// Decodes any supported file to 16kHz mono samples plus its duration in seconds.
pub(crate) fn decode_to_16k_mono(path: &Path) -> Result<(Vec<f32>, f32)> {
    validate_audio_file(path)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (interleaved, rate, channels) = if ext == "wav" {
        decode_wav(path)?
    } else {
        decode_with_symphonia(path, &ext)?
    };
    let samples = resample_to_16k_mono(interleaved, rate, channels)?;
    if samples.is_empty() {
        anyhow::bail!("audio file contains no samples: {}", path.display());
    }
    let duration_secs = samples.len() as f32 / TARGET_SAMPLE_RATE as f32;
    Ok((samples, duration_secs))
}

/// Reads WAV of any common bit depth/channels into interleaved `f32`.
fn decode_wav(path: &Path) -> Result<(Vec<f32>, u32, u16)> {
    let mut reader = hound::WavReader::open(path)
        .with_context(|| format!("failed to open WAV: {}", path.display()))?;
    let spec = reader.spec();
    let interleaved: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        // 64-bit float WAV is vanishingly rare; hound only implements f32.
        (hound::SampleFormat::Float, _) => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .context("failed to decode WAV samples")?,
        (hound::SampleFormat::Int, bits) if bits > 16 => {
            let scale = (1u64 << (bits - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<Vec<_>, _>>()
                .context("failed to decode WAV samples")?
        }
        _ => reader
            .samples::<i16>()
            .map(|s| s.map(|v| v as f32 / 32768.0))
            .collect::<Result<Vec<_>, _>>()
            .context("failed to decode WAV samples")?,
    };
    Ok((interleaved, spec.sample_rate, spec.channels))
}

/// Decodes mp3/m4a/ogg via symphonia into interleaved `f32` + source rate/channels.
fn decode_with_symphonia(path: &Path, extension: &str) -> Result<(Vec<f32>, u32, u16)> {
    let file =
        std::fs::File::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(extension);
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .with_context(|| format!("unsupported or corrupt audio: {}", path.display()))?;
    let mut format = probed.format;

    let track = format
        .default_track()
        .context("audio file has no audio track")?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .context("unsupported audio codec")?;

    let mut interleaved: Vec<f32> = Vec::new();
    let mut channels: usize = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break
            }
            Err(e) => return Err(e).context("failed while reading audio packets"),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let (ch, _) = buffer_shape(&decoded);
                channels = ch;
                append_interleaved(&decoded, &mut interleaved);
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(e).context("failed while decoding audio"),
        }
    }
    if interleaved.is_empty() {
        anyhow::bail!("audio file contains no samples: {}", path.display());
    }
    let params = &format
        .default_track()
        .context("audio track vanished mid-decode")?
        .codec_params;
    let rate = params
        .sample_rate
        .context("audio file has unknown sample rate")?;
    Ok((interleaved, rate, channels as u16))
}

/// Channel count of a decoded buffer (frames are derived from the vec length).
fn buffer_shape(buf: &AudioBufferRef) -> (usize, usize) {
    macro_rules! shape {
        ($b:expr) => {
            ($b.spec().channels.count(), $b.frames())
        };
    }
    match buf {
        AudioBufferRef::U8(b) => shape!(b),
        AudioBufferRef::U16(b) => shape!(b),
        AudioBufferRef::U24(b) => shape!(b),
        AudioBufferRef::U32(b) => shape!(b),
        AudioBufferRef::S8(b) => shape!(b),
        AudioBufferRef::S16(b) => shape!(b),
        AudioBufferRef::S24(b) => shape!(b),
        AudioBufferRef::S32(b) => shape!(b),
        AudioBufferRef::F32(b) => shape!(b),
        AudioBufferRef::F64(b) => shape!(b),
    }
}

/// Appends one decoded buffer as interleaved `f32` (frame-major, channel-minor).
fn append_interleaved(buf: &AudioBufferRef, out: &mut Vec<f32>) {
    macro_rules! append {
        ($b:expr) => {
            interleave_buffer($b, out)
        };
    }
    match buf {
        AudioBufferRef::U8(b) => append!(b),
        AudioBufferRef::U16(b) => append!(b),
        AudioBufferRef::U24(b) => append!(b),
        AudioBufferRef::U32(b) => append!(b),
        AudioBufferRef::S8(b) => append!(b),
        AudioBufferRef::S16(b) => append!(b),
        AudioBufferRef::S24(b) => append!(b),
        AudioBufferRef::S32(b) => append!(b),
        AudioBufferRef::F32(b) => append!(b),
        AudioBufferRef::F64(b) => append!(b),
    }
}

fn interleave_buffer<S>(buf: &AudioBuffer<S>, out: &mut Vec<f32>)
where
    S: Sample + IntoSample<f32>,
{
    let channels = buf.spec().channels.count();
    let frames = buf.frames();
    out.reserve(frames * channels);
    for frame in 0..frames {
        for ch in 0..channels {
            out.push(buf.chan(ch)[frame].into_sample());
        }
    }
}

/// True when the probe recognizes in-memory bytes as the hinted container.
/// Smoke-test hook proving the symphonia demuxers are compiled in.
#[allow(dead_code)]
pub(crate) fn probe_recognizes(data: &[u8], extension: &str) -> bool {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(data.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(extension);
    symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("probes")
            .join(name)
    }

    #[test]
    fn extension_allowlist_should_accept_wav_mp3_m4a_ogg_and_reject_others() {
        for ext in [
            "wav", "mp3", "m4a", "ogg", "mp4", "aac", "flac", "WAV", "MP3",
        ] {
            assert!(
                extension_allowed(&PathBuf::from(format!("clip.{ext}"))),
                "{ext} should be allowed"
            );
        }
        for ext in ["txt", "webm", "opus", ""] {
            assert!(
                !extension_allowed(&PathBuf::from(format!("clip.{ext}"))),
                "{ext} should be rejected"
            );
        }
    }

    #[test]
    fn validate_should_reject_missing_path() {
        let err = validate_audio_file(&fixture("does-not-exist.wav")).unwrap_err();
        assert!(err.to_string().contains("not found"), "{err:#}");
    }

    #[test]
    fn validate_should_reject_directories() {
        let err = validate_audio_file(&fixture("")).unwrap_err();
        // assets/probes exists as a dir → passes the exists check, fails is_file
        assert!(
            err.to_string().contains("not a file") || err.to_string().contains("not found"),
            "{err:#}"
        );
    }

    #[test]
    fn decode_wav_fixture_should_return_16k_mono_matching_hound_duration() {
        let wav = fixture("speech_test.wav");
        if !wav.exists() {
            eprintln!("SKIP: speech_test.wav missing");
            return;
        }
        let reader = hound::WavReader::open(&wav).expect("open fixture");
        let spec = reader.spec();
        let expected_secs = reader.duration() as f32 / spec.sample_rate as f32;

        let (samples, duration_secs) = decode_to_16k_mono(&wav).expect("decode fixture");
        assert!(!samples.is_empty());
        assert_eq!(
            samples.len(),
            (duration_secs * TARGET_SAMPLE_RATE as f32) as usize
        );
        assert!((duration_secs - expected_secs).abs() < 0.05 * expected_secs.max(1.0));
    }

    /// Minimal valid MPEG-1 Layer III stream: ID3v2.3 tag with a real TIT2
    /// frame (like tagged real-world files — an empty size-0 tag trips the
    /// probe's EOF handling) followed by identical 128kbps/44.1kHz frames
    /// (header `FF FB 90 00`). Back-to-back identical frames keep every sync
    /// search and next-frame check valid; the stream is long because the
    /// probe reads ahead and short streams hit EOF.
    fn synthetic_mp3() -> Vec<u8> {
        const FRAME_LEN: usize = 417; // floor(144 * 128000 / 44100)
        let mut mp3 = b"ID3\x03\x00\x00\x00\x00\x00\x0f".to_vec(); // tag size 15
        mp3.extend_from_slice(b"TIT2\x00\x00\x00\x05\x00\x00\x00test");
        for _ in 0..64 {
            mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            mp3.resize(mp3.len() + FRAME_LEN - 4, 0);
        }
        mp3
    }

    /// Ogg page checksum: MSB-first CRC-32, poly 0x04C11DB7, init 0, no xorout
    /// (matches the `ogg` crate's `vorbis_crc32_update(0, ...)` chain).
    fn ogg_checksum(data: &[u8]) -> u32 {
        let mut crc = 0u32;
        for &byte in data {
            crc ^= u32::from(byte) << 24;
            for _ in 0..8 {
                if crc & 0x8000_0000 != 0 {
                    crc = (crc << 1) ^ 0x04C1_1DB7;
                } else {
                    crc <<= 1;
                }
            }
        }
        crc
    }

    /// Minimal valid Ogg Opus stream: OpusHead BOS page + OpusTags page +
    /// one audio-packet EOS page. The demuxer only commits once an audio
    /// packet is buffered, so fewer pages end in "end of stream".
    /// (Vorbis would additionally need full codebook setup headers, which is
    /// why Opus carries this smoke test; both share the generic decode loop.)
    fn synthetic_ogg() -> Vec<u8> {
        fn page(serial: u32, seq: u32, flags: u8, granule: u64, packet: &[u8]) -> Vec<u8> {
            let mut page = Vec::new();
            page.extend_from_slice(b"OggS");
            page.push(0x00);
            page.push(flags);
            page.extend_from_slice(&granule.to_le_bytes());
            page.extend_from_slice(&serial.to_le_bytes());
            page.extend_from_slice(&seq.to_le_bytes());
            page.extend_from_slice(&[0, 0, 0, 0]);
            page.push(1);
            page.push(packet.len() as u8);
            page.extend_from_slice(packet);
            let checksum = ogg_checksum(&page);
            page[22..26].copy_from_slice(&checksum.to_le_bytes());
            page
        }
        let mut head = b"OpusHead".to_vec();
        head.push(1); // version
        head.push(1); // mono
        head.extend_from_slice(&312u16.to_le_bytes()); // preskip
        head.extend_from_slice(&48000u32.to_le_bytes()); // input rate
        head.extend_from_slice(&0i16.to_le_bytes()); // gain
        head.push(0); // mapping family 0
        let mut tags = b"OpusTags".to_vec();
        tags.extend_from_slice(&4u32.to_le_bytes());
        tags.extend_from_slice(b"test");
        tags.extend_from_slice(&0u32.to_le_bytes());
        let mut ogg = page(0x9, 0, 0x02, 0, &head);
        ogg.extend(page(0x9, 1, 0x00, 0, &tags));
        ogg.extend(page(0x9, 2, 0x04, 960, &[0xFC]));
        ogg
    }

    #[test]
    fn symphonia_probe_should_recognize_synthetic_mp3() {
        assert!(
            probe_recognizes(&synthetic_mp3(), "mp3"),
            "probe should accept a valid mp3 stream"
        );
    }

    #[test]
    fn symphonia_probe_should_recognize_synthetic_ogg() {
        assert!(
            probe_recognizes(&synthetic_ogg(), "ogg"),
            "probe should accept a valid ogg opus stream"
        );
    }

    #[test]
    fn symphonia_probe_should_reject_garbage() {
        assert!(
            !probe_recognizes(b"definitely not audio data at all", "mp3"),
            "probe should reject garbage"
        );
    }
}
