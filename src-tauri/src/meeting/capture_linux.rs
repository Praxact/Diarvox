//! System-audio channel on Linux: the default sink monitor.
//!
//! `parec` (PipeWire's Pulse bridge or PulseAudio) is the primary backend
//! because it streams raw S16LE to stdout. `pw-record` on the Ubuntu 22.04
//! PipeWire baseline (0.3.48) writes WAV through libsndfile, which refuses
//! pipe writes, so it cannot feed the spool directly.
//!
//! When `parec` is unavailable, the bundled OpenWhispr-derived PipeWire helper
//! captures the default sink monitor natively. It emits 24 kHz mono S16LE,
//! which [`StreamResampler`] converts to the 16 kHz spool format.

use anyhow::{bail, Context, Result};
use parking_lot::Mutex;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

use crate::audio::rms_level;

use super::resample::StreamResampler;
use super::spool::Spool;
use super::ChannelLevels;
use super::SAMPLE_RATE;

/// The native helper negotiates 24 kHz mono, matching OpenWhispr's helper.
const NATIVE_RATE: u32 = 24_000;
/// How long a backend may stay alive without producing audio before we accept
/// it. Some monitor sources do not emit a frame until something plays.
const STARTUP_GRACE: Duration = Duration::from_millis(750);
/// Poll interval while waiting for a backend or checking its exit status.
const STARTUP_POLL: Duration = Duration::from_millis(25);
/// Poll interval for the capture loop, so Stop is noticed promptly.
const READ_POLL: Duration = Duration::from_millis(50);
/// Upper bound for one-shot `pactl`/`wpctl` probes.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);
/// Gaps shorter than this are packet jitter, not idle time.
const MIN_GAP_SECS: f64 = 0.05;

/// Starts the Linux system capture thread and waits for a backend to open, so
/// a missing sink fails `MeetingSession::start` instead of recording the mic
/// channel alone.
pub(crate) fn spawn(
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    spool: Spool,
    started: Instant,
) -> Result<JoinHandle<Result<()>>> {
    super::spawn_capture(
        "meeting-system-capture",
        "system audio",
        stop,
        move |stop, ready| run(stop, levels, spool, started, ready),
    )
}

fn run(
    stop: Arc<AtomicBool>,
    levels: Arc<ChannelLevels>,
    mut spool: Spool,
    started: Instant,
    ready: SyncSender<Result<(), String>>,
) -> Result<()> {
    let mut capture = match start_capture() {
        Ok(capture) => capture,
        Err(err) => {
            let _ = ready.send(Err(err.to_string()));
            return Err(err);
        }
    };
    let mut converter = match Converter::new(capture.kind) {
        Ok(converter) => converter,
        Err(err) => {
            let _ = ready.send(Err(err.to_string()));
            return Err(err);
        }
    };
    let _ = ready.send(Ok(()));

    let mut carry = Vec::new();
    let mut outcome = capture_until_stopped(
        &stop,
        &mut spool,
        &levels,
        &mut capture,
        &mut converter,
        &mut carry,
        started,
    );

    // Stop the backend before draining, so the reader can finish and the last
    // buffered frames still reach the spool.
    let rest = capture.drain();
    if outcome.is_ok() {
        for chunk in rest {
            if spool.is_full() {
                break;
            }
            if let Err(err) = process_chunk(
                &mut carry,
                &mut converter,
                &chunk,
                &mut spool,
                &levels,
                started,
            ) {
                outcome = Err(err);
                break;
            }
        }
    }
    outcome?;

    let tail = converter.finish()?;
    if !tail.is_empty() {
        spool.append(&tail)?;
    }
    pad_spool_to(&mut spool, started.elapsed().as_secs_f64())?;
    spool.flush()?;
    Ok(())
}

fn capture_until_stopped(
    stop: &AtomicBool,
    spool: &mut Spool,
    levels: &ChannelLevels,
    capture: &mut StartedCapture,
    converter: &mut Converter,
    carry: &mut Vec<u8>,
    started: Instant,
) -> Result<()> {
    loop {
        if stop.load(Ordering::Relaxed) || spool.is_full() {
            return Ok(());
        }

        let chunk = match capture.take_pending() {
            Some(chunk) => chunk,
            None => match capture.rx.recv_timeout(READ_POLL) {
                Ok(chunk) => chunk,
                Err(RecvTimeoutError::Timeout) => {
                    let status = capture
                        .child
                        .try_wait()
                        .context("failed to poll the system audio process")?;
                    if let Some(status) = status {
                        bail!(
                            "system audio capture exited unexpectedly ({status}){}",
                            stderr_suffix(capture)
                        );
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let status = capture
                        .child
                        .try_wait()
                        .context("failed to poll the system audio process")?;
                    if let Some(status) = status {
                        bail!(
                            "system audio capture exited unexpectedly ({status}){}",
                            stderr_suffix(capture)
                        );
                    }
                    bail!(
                        "system audio capture closed its audio stream{}",
                        stderr_suffix(capture)
                    );
                }
            },
        };

        process_chunk(carry, converter, &chunk, spool, levels, started)?;
    }
}

fn process_chunk(
    carry: &mut Vec<u8>,
    converter: &mut Converter,
    bytes: &[u8],
    spool: &mut Spool,
    levels: &ChannelLevels,
    started: Instant,
) -> Result<()> {
    let samples = decode_s16le(carry, bytes);
    if samples.is_empty() {
        return Ok(());
    }
    let mono = converter.push(&samples)?;
    if mono.is_empty() {
        return Ok(());
    }

    // Monitor sources normally stream silence while the sink is idle. If a
    // backend stalls anyway, pad so this channel stays on the session clock.
    let audio_end = started.elapsed().as_secs_f64();
    let audio_start = audio_end - mono.len() as f64 / SAMPLE_RATE as f64;
    pad_spool_to(spool, audio_start)?;
    spool.append(&mono)?;
    levels.set_system(rms_level(&mono));
    Ok(())
}

fn pad_spool_to(spool: &mut Spool, target_secs: f64) -> Result<()> {
    let gap_secs = target_secs - spool.duration_secs();
    if gap_secs > MIN_GAP_SECS {
        spool.append_silence((gap_secs * SAMPLE_RATE as f64) as usize)?;
    }
    Ok(())
}

/// Tries the Pulse-compatible CLI first, then the bundled PipeWire helper.
/// Errors are accumulated so the user sees every missing dependency.
fn start_capture() -> Result<StartedCapture> {
    let mut failures = Vec::new();

    match resolve_sink_name() {
        Ok(sink) => match spawn_streaming(parec_command(&sink), CaptureKind::Parec, "parec") {
            Ok(capture) => return Ok(capture),
            Err(err) => failures.push(format!("parec: {err:#}")),
        },
        Err(err) => failures.push(format!("default sink: {err:#}")),
    }

    match resolve_helper() {
        Some(helper) => {
            match spawn_streaming(
                native_command(&helper),
                CaptureKind::Native,
                "PipeWire audio helper",
            ) {
                Ok(capture) => return Ok(capture),
                Err(err) => failures.push(format!("PipeWire audio helper: {err:#}")),
            }
        }
        None => failures.push(
            "PipeWire audio helper is not built (run npm run build:linux-system-audio)".into(),
        ),
    }

    bail!(
        "no system audio capture backend worked: {}",
        failures.join("; ")
    )
}

fn parec_command(sink: &str) -> Command {
    let monitor = format!("{sink}.monitor");
    let mut command = Command::new("parec");
    command.args([
        "--raw",
        "--format=s16le",
        "--rate=16000",
        "--channels=1",
        "--device",
        &monitor,
    ]);
    command
}

fn native_command(helper: &Path) -> Command {
    let mut command = Command::new(helper);
    command.arg("start");
    command
}

/// Resolves the default sink name for `parec`. PipeWire exposes it through
/// `pipewire-pulse`; pure PulseAudio uses the same `pactl` query.
fn resolve_sink_name() -> Result<String> {
    let mut errors = Vec::new();

    match run_bounded("pactl", &["get-default-sink"]) {
        Ok(output) => {
            let name = output.trim();
            if !name.is_empty() {
                return Ok(name.to_string());
            }
            errors.push("pactl reported no default sink".to_string());
        }
        Err(err) => errors.push(format!("{err:#}")),
    }

    if let Ok(info) = run_bounded("pactl", &["info"]) {
        if let Some(name) = parse_pactl_info_sink(&info) {
            return Ok(name);
        }
    }

    if let Ok(output) = run_bounded("wpctl", &["inspect", "@DEFAULT_AUDIO_SINK@"]) {
        if let (_, Some(name)) = parse_wpctl_inspect(&output) {
            return Ok(name);
        }
    }

    if let Ok(status) = run_bounded("wpctl", &["status"]) {
        if let Some(id) = parse_wpctl_default_sink_id(&status) {
            if let Ok(output) = run_bounded("wpctl", &["inspect", &id.to_string()]) {
                if let (_, Some(name)) = parse_wpctl_inspect(&output) {
                    return Ok(name);
                }
            }
        }
    }

    bail!(
        "no default system audio output was found ({}). Connect an output device and check that PipeWire or PulseAudio is running.",
        errors.join("; ")
    )
}

fn run_bounded(program: &str, args: &[&str]) -> Result<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                anyhow::anyhow!("{program} not found (install pulseaudio-utils)")
            }
            _ => anyhow::anyhow!("failed to run {program}: {err}"),
        })?;

    let status = match child
        .wait_timeout(COMMAND_TIMEOUT)
        .context("failed to wait for the audio probe command")?
    {
        Some(status) => status,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{program} timed out after {COMMAND_TIMEOUT:?}");
        }
    };

    let mut stdout = String::new();
    if let Some(mut out) = child.stdout.take() {
        out.read_to_string(&mut stdout)?;
    }
    let mut stderr = String::new();
    if let Some(mut err) = child.stderr.take() {
        err.read_to_string(&mut stderr)?;
    }

    if !status.success() {
        let detail = stderr.trim();
        bail!(
            "{program} {} failed{}",
            args.join(" "),
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            }
        );
    }
    Ok(stdout)
}

fn resolve_helper() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("DIARVOX_SYSTEM_AUDIO_HELPER") {
        candidates.push(PathBuf::from(path));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("linux-system-audio-helper"));
            candidates.push(dir.join("resources").join("linux-system-audio-helper"));
        }
    }
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../vendor/linux/linux-system-audio-helper"),
    );
    candidates.push(PathBuf::from("vendor/linux/linux-system-audio-helper"));
    candidates.into_iter().find(|path| path.is_file())
}

fn spawn_streaming(
    mut command: Command,
    kind: CaptureKind,
    label: &'static str,
) -> Result<StartedCapture> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => anyhow::anyhow!("{label} not found"),
        _ => anyhow::anyhow!("failed to start {label}: {err}"),
    })?;
    let stdout = child
        .stdout
        .take()
        .context("system audio capture did not expose stdout")?;
    let stderr = child
        .stderr
        .take()
        .context("system audio capture did not expose stderr")?;

    let (tx, rx) = mpsc::sync_channel(8);
    let reader = thread::Builder::new()
        .name("meeting-system-reader".into())
        .spawn(move || read_stdout(stdout, tx))
        .context("failed to spawn the system audio reader thread")?;

    let stderr_log = Arc::new(Mutex::new(String::new()));
    let log = Arc::clone(&stderr_log);
    let stderr_thread = thread::Builder::new()
        .name("meeting-system-stderr".into())
        .spawn(move || read_stderr(stderr, log))
        .context("failed to spawn the system audio stderr thread")?;

    match wait_for_start(&mut child, &rx) {
        Ok(pending) => Ok(StartedCapture {
            child,
            rx,
            reader: Some(reader),
            stderr: Some(stderr_thread),
            stderr_log,
            pending,
            kind,
            terminated: false,
        }),
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            drop(rx); // unblocks the reader if it is waiting to send
            let _ = reader.join();
            let _ = stderr_thread.join();
            let detail = stderr_text(&stderr_log);
            if detail.is_empty() {
                Err(anyhow::anyhow!("{label} failed to start: {err}"))
            } else {
                Err(anyhow::anyhow!("{label} failed to start: {err} ({detail})"))
            }
        }
    }
}

fn wait_for_start(child: &mut Child, rx: &Receiver<Vec<u8>>) -> Result<Vec<u8>> {
    let deadline = Instant::now() + STARTUP_GRACE;
    loop {
        if let Some(status) = child
            .try_wait()
            .context("failed to poll the system audio process")?
        {
            bail!("exited with {status}");
        }

        match rx.recv_timeout(STARTUP_POLL) {
            Ok(chunk) => return Ok(chunk),
            Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => return Ok(Vec::new()),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                match child
                    .try_wait()
                    .context("failed to poll the system audio process")?
                {
                    Some(status) => bail!("exited with {status}"),
                    None => bail!("closed its audio stream during startup"),
                }
            }
        }
    }
}

fn read_stdout(mut stdout: impl Read, tx: SyncSender<Vec<u8>>) {
    let mut buffer = vec![0u8; 8_192];
    loop {
        match stdout.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if tx.send(buffer[..read].to_vec()).is_err() {
                    break;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn read_stderr(mut stderr: impl Read, log: Arc<Mutex<String>>) {
    let mut buffer = [0u8; 1_024];
    loop {
        match stderr.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => append_stderr(&log, &buffer[..read]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn append_stderr(log: &Mutex<String>, bytes: &[u8]) {
    const MAX_BYTES: usize = 4_096;

    let mut log = log.lock();
    log.push_str(&String::from_utf8_lossy(bytes));
    if log.len() > MAX_BYTES {
        let mut cut = log.len() - MAX_BYTES;
        while !log.is_char_boundary(cut) {
            cut += 1;
        }
        log.drain(..cut);
    }
}

fn stderr_text(log: &Arc<Mutex<String>>) -> String {
    log.lock().trim().to_string()
}

fn stderr_suffix(capture: &StartedCapture) -> String {
    let detail = stderr_text(&capture.stderr_log);
    if detail.is_empty() {
        String::new()
    } else {
        format!(": {detail}")
    }
}

fn decode_s16le(carry: &mut Vec<u8>, bytes: &[u8]) -> Vec<f32> {
    carry.extend_from_slice(bytes);
    let usable = carry.len() - carry.len() % 2;
    let mut samples = Vec::with_capacity(usable / 2);
    for pair in carry[..usable].as_chunks::<2>().0 {
        samples.push(i16::from_le_bytes(*pair) as f32 / 32768.0);
    }
    carry.drain(..usable);
    samples
}

fn parse_pactl_info_sink(info: &str) -> Option<String> {
    info.lines()
        .find_map(|line| line.strip_prefix("Default Sink:"))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn parse_wpctl_inspect(text: &str) -> (Option<u32>, Option<String>) {
    let mut id = None;
    let mut name = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("id ") {
            id = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse().ok());
        } else if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "node.name" {
                let value = value.trim().trim_matches('"');
                name = (!value.is_empty()).then(|| value.to_string());
            }
        }
    }
    (id, name)
}

fn parse_wpctl_default_sink_id(status: &str) -> Option<u32> {
    let mut in_sinks = false;
    for line in status.lines() {
        let line = line.trim();
        if line.ends_with("Sinks:") {
            in_sinks = true;
            continue;
        }
        if in_sinks && line.ends_with(':') {
            in_sinks = false;
            continue;
        }
        if !in_sinks {
            continue;
        }
        let Some((_, rest)) = line.split_once('*') else {
            continue;
        };
        let id = rest.split_whitespace().next()?.trim_end_matches('.');
        return id.parse().ok();
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureKind {
    Parec,
    Native,
}

struct StartedCapture {
    child: Child,
    rx: Receiver<Vec<u8>>,
    reader: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<()>>,
    stderr_log: Arc<Mutex<String>>,
    pending: Vec<u8>,
    kind: CaptureKind,
    terminated: bool,
}

impl StartedCapture {
    fn take_pending(&mut self) -> Option<Vec<u8>> {
        (!self.pending.is_empty()).then(|| std::mem::take(&mut self.pending))
    }

    fn terminate(&mut self) {
        if self.terminated {
            return;
        }
        self.terminated = true;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Kills the backend, drains every queued frame, and joins the helper
    /// threads. Receiving while the reader finishes avoids a full-channel
    /// deadlock.
    fn drain(&mut self) -> Vec<Vec<u8>> {
        self.terminate();
        let mut rest = Vec::new();
        while let Ok(chunk) = self.rx.recv() {
            rest.push(chunk);
        }
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.stderr.take() {
            let _ = handle.join();
        }
        rest
    }
}

impl Drop for StartedCapture {
    fn drop(&mut self) {
        let _ = self.drain();
    }
}

enum Converter {
    Pcm,
    Resample(StreamResampler),
}

impl Converter {
    fn new(kind: CaptureKind) -> Result<Self> {
        match kind {
            CaptureKind::Parec => Ok(Self::Pcm),
            CaptureKind::Native => Ok(Self::Resample(StreamResampler::new(NATIVE_RATE, 1)?)),
        }
    }

    fn push(&mut self, samples: &[f32]) -> Result<Vec<f32>> {
        match self {
            Self::Pcm => Ok(samples.to_vec()),
            Self::Resample(resampler) => resampler.push_interleaved(samples),
        }
    }

    fn finish(&mut self) -> Result<Vec<f32>> {
        match self {
            Self::Pcm => Ok(Vec::new()),
            Self::Resample(resampler) => resampler.finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_s16le_should_convert_and_keep_a_trailing_byte() {
        let mut carry = Vec::new();

        let samples = decode_s16le(&mut carry, &[0x00, 0x40, 0x00]);

        assert_eq!(samples.len(), 1);
        assert!((samples[0] - 0.5).abs() < 1e-6);
        assert_eq!(carry, vec![0x00]);
    }

    #[test]
    fn decode_s16le_should_finish_an_odd_sample_on_the_next_chunk() {
        let mut carry = vec![0x00];

        let samples = decode_s16le(&mut carry, &[0xc0]);

        assert_eq!(samples, vec![-0.5]);
        assert!(carry.is_empty());
    }

    #[test]
    fn decode_s16le_should_ignore_empty_input() {
        let mut carry = Vec::new();

        assert!(decode_s16le(&mut carry, &[]).is_empty());
    }

    #[test]
    fn pactl_info_should_expose_the_default_sink() {
        let info =
            "Server Name: PulseAudio\nDefault Sink: alsa_output.pci-0000_00_1f.3.analog-stereo\n";

        assert_eq!(
            parse_pactl_info_sink(info).as_deref(),
            Some("alsa_output.pci-0000_00_1f.3.analog-stereo")
        );
    }

    #[test]
    fn wpctl_status_should_find_the_default_sink_id() {
        let status = r#"
Audio
 ├─ Devices:
 │      50. Built-in Audio
 ├─ Sinks:
 │  *   52. Built-in Audio Analog Stereo        [vol: 0.40]
 │      53. HDMI Output
 ├─ Sources:
 │  *   54. Built-in Audio Analog Stereo
"#;

        assert_eq!(parse_wpctl_default_sink_id(status), Some(52));
    }

    #[test]
    fn wpctl_status_should_return_none_without_a_default_sink() {
        let status = "Audio\n ├─ Sinks:\n │      53. HDMI Output\n ├─ Sources:\n";

        assert_eq!(parse_wpctl_default_sink_id(status), None);
    }

    #[test]
    fn wpctl_inspect_should_read_the_node_id_and_name() {
        let text = "id 52\ntype PipeWire:Interface:Node\n  node.name = \"alsa_output.pci-0000_00_1f.3.analog-stereo\"\n";

        assert_eq!(
            parse_wpctl_inspect(text),
            (
                Some(52),
                Some("alsa_output.pci-0000_00_1f.3.analog-stereo".to_string())
            )
        );
    }

    #[test]
    fn parec_should_capture_the_monitor_of_the_resolved_sink() {
        let command = parec_command("alsa_output.test");
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();

        assert!(args.contains(&"alsa_output.test.monitor".to_string()));
        assert!(args.contains(&"--raw".to_string()));
        assert!(args.contains(&"--rate=16000".to_string()));
        assert!(args.contains(&"--channels=1".to_string()));
    }

    #[test]
    fn native_helper_should_be_started_in_capture_mode() {
        let command = native_command(Path::new("/tmp/linux-system-audio-helper"));
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();

        assert_eq!(args, vec!["start"]);
    }
}
