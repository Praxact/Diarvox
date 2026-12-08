//! System-audio channel on Linux: the default sink monitor.
//!
//! `parec` (PipeWire's Pulse bridge or PulseAudio) streams raw S16LE to
//! stdout, so it can feed the spool directly. `parec` and `pactl` are provided
//! by `pulseaudio-utils`; PipeWire desktops normally expose them through
//! `pipewire-pulse`.

use anyhow::{anyhow, bail, Context, Result};
use parking_lot::Mutex;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

use crate::audio::rms_level;

use super::spool::Spool;
use super::ChannelLevels;
use super::SAMPLE_RATE;

/// User-facing hint for the only Linux system-audio backend.
const PAREC_INSTALL_HINT: &str = "parec is required for Linux system audio capture; \
     install pulseaudio-utils (parec, pactl); PipeWire users normally get them \
     through pipewire-pulse";
const PAREC_ENV: &str = "DIARVOX_PAREC";
const PACTL_ENV: &str = "DIARVOX_PACTL";
const PULSE_TOOLS_DIR: &str = "pulse-tools";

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

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedTool {
    name: &'static str,
    path: PathBuf,
    bundled: bool,
}

/// Resolves `parec`/`pactl` from an explicit override, the system `PATH`, then
/// the AppImage's private `pulse-tools` directory.
fn resolve_tool(name: &'static str, env_var: &'static str) -> Result<ResolvedTool> {
    let path_var = std::env::var_os("PATH");
    resolve_tool_with(
        name,
        env_var,
        std::env::var_os(env_var).map(PathBuf::from),
        path_var.as_deref(),
        bundled_tool_candidates(name),
    )
}

fn resolve_tool_with(
    name: &'static str,
    env_var: &'static str,
    env_override: Option<PathBuf>,
    path_var: Option<&OsStr>,
    bundled: Vec<PathBuf>,
) -> Result<ResolvedTool> {
    if let Some(path) = env_override {
        if is_executable(&path) {
            return Ok(ResolvedTool {
                name,
                path,
                bundled: false,
            });
        }
        bail!(
            "{env_var} points to {}, but it is not an executable file",
            path.display()
        );
    }

    if let Some(path) = find_on_path(name, path_var) {
        return Ok(ResolvedTool {
            name,
            path,
            bundled: false,
        });
    }

    if let Some(path) = bundled.into_iter().find(|path| is_executable(path)) {
        return Ok(ResolvedTool {
            name,
            path,
            bundled: true,
        });
    }

    bail!("{name} was not found; set {env_var}, add it to PATH, or install pulseaudio-utils")
}

fn find_on_path(name: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    path_var
        .into_iter()
        .flat_map(std::env::split_paths)
        .map(|dir| dir.join(name))
        .find(|path| is_executable(path))
}

fn bundled_tool_candidates(name: &str) -> Vec<PathBuf> {
    let relative = format!("{PULSE_TOOLS_DIR}/{name}");
    let mut candidates = Vec::new();

    if let Some(path) = crate::whisper::resource_candidate(&relative) {
        candidates.push(path);
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(&relative));
            for ancestor in dir.ancestors() {
                candidates.push(ancestor.join("vendor/linux").join(&relative));
            }
        }
    }

    candidates
}

fn is_executable(path: &Path) -> bool {
    path.metadata()
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn command_for(tool: &ResolvedTool) -> Command {
    let mut command = Command::new(&tool.path);
    if tool.bundled {
        if let Some(parent) = tool.path.parent() {
            command.env("LD_LIBRARY_PATH", library_path(&parent.join("lib")));
        }
    }
    command
}

fn library_path(lib_dir: &Path) -> OsString {
    let mut paths = vec![lib_dir.to_path_buf()];
    if let Some(existing) = std::env::var_os("LD_LIBRARY_PATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    std::env::join_paths(paths).unwrap_or_else(|_| lib_dir.as_os_str().to_os_string())
}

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
    let _ = ready.send(Ok(()));

    let mut carry = Vec::new();
    let mut outcome = capture_until_stopped(
        &stop,
        &mut spool,
        &levels,
        &mut capture,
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
            if let Err(err) = process_chunk(&mut carry, &chunk, &mut spool, &levels, started) {
                outcome = Err(err);
                break;
            }
        }
    }
    outcome?;

    pad_spool_to(&mut spool, started.elapsed().as_secs_f64())?;
    spool.flush()?;
    Ok(())
}

fn capture_until_stopped(
    stop: &AtomicBool,
    spool: &mut Spool,
    levels: &ChannelLevels,
    capture: &mut StartedCapture,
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

        process_chunk(carry, &chunk, spool, levels, started)?;
    }
}

fn process_chunk(
    carry: &mut Vec<u8>,
    bytes: &[u8],
    spool: &mut Spool,
    levels: &ChannelLevels,
    started: Instant,
) -> Result<()> {
    let samples = decode_s16le(carry, bytes);
    if samples.is_empty() {
        return Ok(());
    }

    // Monitor sources normally stream silence while the sink is idle. If a
    // backend stalls anyway, pad so this channel stays on the session clock.
    let audio_end = started.elapsed().as_secs_f64();
    let audio_start = audio_end - samples.len() as f64 / SAMPLE_RATE as f64;
    pad_spool_to(spool, audio_start)?;
    spool.append(&samples)?;
    levels.set_system(rms_level(&samples));
    Ok(())
}

fn pad_spool_to(spool: &mut Spool, target_secs: f64) -> Result<()> {
    let gap_secs = target_secs - spool.duration_secs();
    if gap_secs > MIN_GAP_SECS {
        spool.append_silence((gap_secs * SAMPLE_RATE as f64) as usize)?;
    }
    Ok(())
}

/// Starts the only Linux system-audio backend, `parec`, against the monitor of
/// the default sink. A missing sink or missing `parec` fails meeting start with
/// an actionable error instead of recording a silent system channel.
fn start_capture() -> Result<StartedCapture> {
    let parec = resolve_tool("parec", PAREC_ENV).context(PAREC_INSTALL_HINT)?;
    let sink = resolve_sink_name().context(
        "no default system audio output was found; connect an output device and check that \
         PipeWire or PulseAudio is running",
    )?;

    spawn_streaming(parec_command(&parec, &sink), "parec").context(PAREC_INSTALL_HINT)
}

fn parec_command(parec: &ResolvedTool, sink: &str) -> Command {
    let monitor = format!("{sink}.monitor");
    let mut command = command_for(parec);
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

/// Resolves the default sink name for `parec`. PipeWire exposes it through
/// `pipewire-pulse`; pure PulseAudio uses the same `pactl` query.
fn resolve_sink_name() -> Result<String> {
    let mut errors = Vec::new();
    let pactl = resolve_tool("pactl", PACTL_ENV);

    if let Ok(pactl) = &pactl {
        match run_bounded(pactl, &["get-default-sink"]) {
            Ok(output) => {
                let name = output.trim();
                if !name.is_empty() {
                    return Ok(name.to_string());
                }
                errors.push("pactl reported no default sink".to_string());
            }
            Err(err) => errors.push(format!("{err:#}")),
        }

        if let Ok(info) = run_bounded(pactl, &["info"]) {
            if let Some(name) = parse_pactl_info_sink(&info) {
                return Ok(name);
            }
        }
    } else if let Err(err) = pactl {
        errors.push(format!("{err:#}"));
    }

    if let Ok(output) = run_system_bounded("wpctl", &["inspect", "@DEFAULT_AUDIO_SINK@"]) {
        if let (_, Some(name)) = parse_wpctl_inspect(&output) {
            return Ok(name);
        }
    }

    if let Ok(status) = run_system_bounded("wpctl", &["status"]) {
        if let Some(id) = parse_wpctl_default_sink_id(&status) {
            if let Ok(output) = run_system_bounded("wpctl", &["inspect", &id.to_string()]) {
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

fn run_bounded(tool: &ResolvedTool, args: &[&str]) -> Result<String> {
    run_command(command_for(tool), tool.name, &tool.path, args)
}

fn run_system_bounded(program: &str, args: &[&str]) -> Result<String> {
    run_command(Command::new(program), program, Path::new(program), args)
}

fn run_command(mut command: Command, label: &str, path: &Path, args: &[&str]) -> Result<String> {
    let mut child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                anyhow!("{label} not found at {}", path.display())
            }
            _ => anyhow!("failed to run {label} at {}: {err}", path.display()),
        })?;

    let status = match child
        .wait_timeout(COMMAND_TIMEOUT)
        .context("failed to wait for the audio probe command")?
    {
        Some(status) => status,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{label} timed out after {COMMAND_TIMEOUT:?}");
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
            "{label} {} failed{}",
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

fn spawn_streaming(mut command: Command, label: &'static str) -> Result<StartedCapture> {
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

struct StartedCapture {
    child: Child,
    rx: Receiver<Vec<u8>>,
    reader: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<()>>,
    stderr_log: Arc<Mutex<String>>,
    pending: Vec<u8>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "diarvox-{label}-{}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write_exec(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, b"#!/bin/sh\n").unwrap();
        let mut permissions = std::fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions).unwrap();
    }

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
    fn resolver_should_prefer_the_environment_override() {
        let root = temp_root("override");
        let env_tool = root.join("env/parec");
        let system_tool = root.join("system/parec");
        let bundled_tool = root.join("pulse-tools/parec");
        write_exec(&env_tool);
        write_exec(&system_tool);
        write_exec(&bundled_tool);
        let path_var = std::env::join_paths([system_tool.parent().unwrap()]).unwrap();

        let resolved = resolve_tool_with(
            "parec",
            PAREC_ENV,
            Some(env_tool.clone()),
            Some(path_var.as_os_str()),
            vec![bundled_tool],
        )
        .unwrap();

        assert_eq!(resolved.path, env_tool);
        assert!(!resolved.bundled);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn resolver_should_prefer_the_system_path_over_the_bundle() {
        let root = temp_root("system");
        let system_tool = root.join("system/parec");
        let bundled_tool = root.join("pulse-tools/parec");
        write_exec(&system_tool);
        write_exec(&bundled_tool);
        let path_var = std::env::join_paths([system_tool.parent().unwrap()]).unwrap();

        let resolved = resolve_tool_with(
            "parec",
            PAREC_ENV,
            None,
            Some(path_var.as_os_str()),
            vec![bundled_tool],
        )
        .unwrap();

        assert_eq!(resolved.path, system_tool);
        assert!(!resolved.bundled);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn resolver_should_fall_back_to_the_bundled_tool() {
        let root = temp_root("bundled");
        let bundled_tool = root.join("pulse-tools/parec");
        write_exec(&bundled_tool);
        let empty_path = std::env::join_paths([root.join("empty")]).unwrap();

        let resolved = resolve_tool_with(
            "parec",
            PAREC_ENV,
            None,
            Some(empty_path.as_os_str()),
            vec![bundled_tool.clone()],
        )
        .unwrap();

        assert_eq!(resolved.path, bundled_tool);
        assert!(resolved.bundled);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn resolver_should_report_a_missing_tool() {
        let root = temp_root("missing");
        let empty_path = std::env::join_paths([root.join("empty")]).unwrap();

        let error = resolve_tool_with(
            "parec",
            PAREC_ENV,
            None,
            Some(empty_path.as_os_str()),
            Vec::new(),
        )
        .unwrap_err();

        assert!(error.to_string().contains("was not found"));
        assert!(error.to_string().contains(PAREC_ENV));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn bundled_command_should_set_library_path_only_on_the_child() {
        let root = temp_root("library-path");
        let tool_path = root.join("pulse-tools/parec");
        write_exec(&tool_path);
        let tool = ResolvedTool {
            name: "parec",
            path: tool_path,
            bundled: true,
        };
        let parent_before = std::env::var_os("LD_LIBRARY_PATH");

        let command = command_for(&tool);

        assert_eq!(parent_before, std::env::var_os("LD_LIBRARY_PATH"));
        let library_path = command
            .get_envs()
            .find_map(|(key, value)| {
                (key == OsStr::new("LD_LIBRARY_PATH"))
                    .then_some(value)
                    .flatten()
            })
            .expect("bundled tools must set LD_LIBRARY_PATH");
        let first = std::env::split_paths(library_path).next().unwrap();
        assert_eq!(first, root.join("pulse-tools/lib"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn parec_should_capture_the_monitor_of_the_resolved_sink() {
        let parec = ResolvedTool {
            name: "parec",
            path: PathBuf::from("/usr/bin/parec"),
            bundled: false,
        };
        let command = parec_command(&parec, "alsa_output.test");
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
    fn start_capture_error_should_name_pulseaudio_utils_and_not_a_pipewire_helper() {
        assert!(PAREC_INSTALL_HINT.contains("pulseaudio-utils"));
        assert!(PAREC_INSTALL_HINT.contains("parec"));
        assert!(PAREC_INSTALL_HINT.contains("pactl"));
        assert!(PAREC_INSTALL_HINT.contains("pipewire-pulse"));
        assert!(!PAREC_INSTALL_HINT.contains("PipeWire audio helper"));
    }
}
