import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import {
  DEFAULT_GRADIENT_COLORS,
  DEFAULT_GRADIENT_MODE,
  DEFAULT_SOLID_COLOR,
  type GradientMode,
} from './gradient';
import { FEATURES } from '@/config/features';

/** UI-side settings shape (frontend types — mirrors Rust serde camelCase). */
export type DtypeOption = 'f32' | 'f16' | 'bf16';
export type WhisperProviderOption = 'local' | 'groq' | 'openai' | 'openrouter';
export type HotkeyModeOption = 'hold' | 'toggle';
export type ComputeOption = 'auto' | 'cpu' | 'gpu';

export interface OverlayPosition {
  x: number;
  y: number;
}

export interface DictationSettings {
  hotkey: string; // e.g. "Ctrl+Alt"
  hotkeyMode: HotkeyModeOption; // 'hold' (press-and-hold) or 'toggle' (press again to stop)
  micDeviceId: string; // "default" or cpal device id
  dtype: DtypeOption;
  launchAtStartup: boolean;
  restoreClipboard: boolean;
  maxTokens: number;
  visualizerColor: string; // hex color for wave visualizer
  visualizerBackground: string; // hex color for visualizer background
  gradientColors: [string, string, string, string]; // corner glows: BL, TR, BR, TL
  gradientMode: GradientMode; // 'gradient' (4 glows) or 'solid' (one flat color)
  gradientSolidColor: string; // frame hex used when gradientMode is 'solid'
  initialPrompt: string; // domain hint for whisper, empty = no prompt
  whisperModel: string; // e.g. "ggml-base.en.bin" under models/
  whisperProvider: WhisperProviderOption; // local vs cloud
  compute: ComputeOption; // local compute device: auto (self-test) vs forced cpu/gpu
  speakerLabels: boolean; // workspace imports: diarize + Speaker N: lines
}

/** GPU self-test verdict. `mode` records which compute path actually produced a
 *  correct transcript, since a driver can advertise fp16 and compute it wrongly. */
export interface GpuProbe {
  verifiedOk: boolean;
  whisperVersion: string;
  probeRev: number;
  mode?: 'cpu' | 'gpuF16' | 'gpuF32';
}

export const DEFAULT_SETTINGS: DictationSettings = {
  hotkey: 'Ctrl+Alt',
  hotkeyMode: 'hold',
  micDeviceId: 'default',
  dtype: 'f32',
  launchAtStartup: true,
  restoreClipboard: true,
  maxTokens: 256,
  visualizerColor: '#F1F1F1',
  visualizerBackground: '#141414',
  gradientColors: [...DEFAULT_GRADIENT_COLORS],
  gradientMode: DEFAULT_GRADIENT_MODE,
  gradientSolidColor: DEFAULT_SOLID_COLOR,
  initialPrompt: '',
  whisperModel: 'ggml-base.bin',
  whisperProvider: 'local',
  compute: 'auto',
  speakerLabels: false,
};

/** Matches the Rust `DictationSettings` (serde camelCase over invoke). */
export type DictationSettingsPayload = {
  hotkey: string;
  hotkeyMode: string;
  micDeviceId: string | null;
  dtype: string;
  launchAtStartup: boolean;
  restoreClipboard: boolean;
  maxTokens: number;
  visualizerColor: string;
  visualizerBackground: string;
  gradientColors: [string, string, string, string];
  gradientMode: string;
  gradientSolidColor: string;
  overlayPosition?: OverlayPosition;
  initialPrompt: string;
  whisperModel: string;
  whisperProvider: string;
  compute: string;
  speakerLabels: boolean;
};

// Derived from DEFAULT_SETTINGS: the wire format differs only in micDeviceId
// (null = system default) and launchAtStartup (opt-in on first save).
export const DEFAULT_SETTINGS_PAYLOAD: DictationSettingsPayload = {
  ...DEFAULT_SETTINGS,
  micDeviceId: null,
  launchAtStartup: false,
};

/** True when running inside the Tauri shell (vs plain browser dev). */
export const isTauri = (): boolean =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

const LS_KEY = 'dictation-settings:v1';

/** Loads settings. In Tauri via invoke; in browser falls back to localStorage. */
export async function getSettings(): Promise<DictationSettingsPayload> {
  const BAD_PROMPT =
    'The user is dictating in English. Transcribe clearly with proper punctuation.';
  const migrate = (s: DictationSettingsPayload) => {
    let out: DictationSettingsPayload = { ...s };
    if (out.hotkeyMode !== 'hold' && out.hotkeyMode !== 'toggle')
      out = { ...out, hotkeyMode: 'hold' };
    if (out.initialPrompt === BAD_PROMPT) out = { ...out, initialPrompt: '' };
    if (!(out as unknown as { whisperProvider: string }).whisperProvider)
      out = { ...out, whisperProvider: 'local' };
    if (FEATURES.localOnlyTranscription) out = { ...out, whisperProvider: 'local' };
    // Heal stale cloud-era model ids (e.g. whisper-large-v3): local files end with .bin.
    if (FEATURES.localOnlyTranscription && !out.whisperModel.endsWith('.bin'))
      out = { ...out, whisperModel: 'ggml-base.bin' };
    if (out.compute !== 'auto' && out.compute !== 'cpu' && out.compute !== 'gpu')
      out = { ...out, compute: 'auto' };
    if (typeof (out as unknown as { speakerLabels: unknown }).speakerLabels !== 'boolean')
      out = { ...out, speakerLabels: false };
    if (
      !Array.isArray(out.gradientColors) ||
      out.gradientColors.length !== 4 ||
      out.gradientColors.some((c) => typeof c !== 'string')
    )
      out = { ...out, gradientColors: [...DEFAULT_GRADIENT_COLORS] };
    if (out.gradientMode !== 'solid' && out.gradientMode !== 'gradient')
      out = { ...out, gradientMode: DEFAULT_GRADIENT_MODE };
    if (typeof out.gradientSolidColor !== 'string' || !out.gradientSolidColor)
      out = { ...out, gradientSolidColor: DEFAULT_SOLID_COLOR };
    return out;
  };
  if (isTauri()) {
    const raw = await invoke<DictationSettingsPayload>('get_settings');
    return migrate({ ...DEFAULT_SETTINGS_PAYLOAD, ...raw });
  }
  try {
    const raw = localStorage.getItem(LS_KEY);
    if (raw) return migrate({ ...DEFAULT_SETTINGS_PAYLOAD, ...JSON.parse(raw) });
  } catch {
    // ignore corrupt localStorage
  }
  return DEFAULT_SETTINGS_PAYLOAD;
}

/** Saves settings. Applies hotkey + startup toggle in the daemon via invoke. */
export async function saveSettings(settings: DictationSettingsPayload): Promise<DictationSettingsPayload> {
  const payload = FEATURES.localOnlyTranscription
    ? { ...settings, whisperProvider: 'local' }
    : settings;
  if (isTauri()) {
    return invoke<DictationSettingsPayload>('save_settings', { settings: payload });
  } else {
    localStorage.setItem(LS_KEY, JSON.stringify(payload));
    return payload;
  }
}

/** Persists the overlay's final drag position without touching form settings. */
export async function saveOverlayPosition(position: OverlayPosition): Promise<void> {
  if (isTauri()) {
    await invoke('save_overlay_position', { x: position.x, y: position.y });
  }
}

/** Lists cpal input devices (Tauri only; empty in browser). */
export async function getDevices(): Promise<string[]> {
  if (!isTauri()) return [];
  return invoke<string[]>('get_devices');
}

export interface HealthSnapshot {
  provider: string;
  model: string;
  model_downloaded: boolean;
  mic: string | null;
  key_present: boolean;
  cli_present: boolean;
  hotkey: string;
  hotkey_mode: string;
  gpu_verified: boolean | null;
  /** Device a transcription will use, given the current `compute` setting.
   *  Null while the GPU self-test is still pending. */
  active_compute: string | null;
  /** Host speed measurement in use for timeout budgets. Null before the first
   *  calibration has run. */
  calibration: CalibrationInfo | null;
}

/** One-off host timing that sizes transcription timeouts. */
export interface CalibrationInfo {
  /** Wall-clock seconds per second-of-audio per cost unit. */
  cost_rate: number;
  /** Clip length the measurement came from. */
  probe_audio_secs: number;
  whisper_version: string;
  /** True when this no longer matches the installed whisper or calibration logic,
   *  so it will be re-taken at next launch. */
  stale: boolean;
}

export interface LastErrorInfo {
  message: string;
  at_unix_ms: number;
}

export interface TestDictationResult {
  transcript: string;
  latency_ms: number;
}

/** Aggregated readiness (Tauri only; null in browser). */
export async function getHealth(): Promise<HealthSnapshot | null> {
  if (!isTauri()) return null;
  return invoke<HealthSnapshot>('get_health');
}

/** Discards the stored host measurement so the next launch re-times the host. */
export async function recalibrateHost(): Promise<void> {
  if (!isTauri()) return;
  await invoke<void>('recalibrate_host');
}

/** Most recent daemon failure, or null when all clear (Tauri only; null in browser). */
export async function getLastError(): Promise<LastErrorInfo | null> {
  if (!isTauri()) return null;
  return invoke<LastErrorInfo | null>('get_last_error');
}

/** Records ~3s and transcribes without pasting. Throws in plain browser dev. */
export async function testDictation(): Promise<TestDictationResult> {
  if (!isTauri()) throw new Error('Test dictation runs in the app, not the browser');
  return invoke<TestDictationResult>('test_dictation');
}

export interface HistoryEntry {
  at_unix_ms: number;
  provider: string;
  model: string;
  audio_secs: number;
  latency_ms: number;
  chars: number;
  transcript: string;
  ok: boolean;
}

/** Newest-first utterance history (Tauri only; empty in browser). */
export async function listHistory(): Promise<HistoryEntry[]> {
  if (!isTauri()) return [];
  return invoke<HistoryEntry[]>('list_history');
}

/** Clears the history file. No-op in browser dev. */
export async function clearHistory(): Promise<void> {
  if (!isTauri()) return;
  await invoke('clear_history');
}

/** Copies text to the OS clipboard. No-op in browser dev. */
export async function copyText(text: string): Promise<void> {
  if (!isTauri()) return;
  await invoke('copy_text', { text });
}

/** Workspace file transcription (Phase 2 bridge to `transcribe_audio_file`). */

export interface TranscriptionSegment {
  start_secs: number;
  end_secs: number;
  text: string;
}

export interface FileTranscriptionResult {
  transcript: string;
  audio_secs: number;
  latency_ms: number;
  chars: number;
  segments: TranscriptionSegment[];
  label_error: string | null;
}

export interface TranscribeProgress {
  job_id: string;
  chunk: number;
  chunks: number;
  status: string;
  source: string; // originating tab: 'file' | 'url'
}

/** Opens the native audio picker (multi-select). Empty when cancelled or in browser dev. */
export async function pickAudioFiles(): Promise<string[]> {
  if (!isTauri()) return [];
  const selected = await open({
    multiple: true,
    directory: false,
    filters: [{ name: 'Audio', extensions: ['wav', 'mp3', 'm4a', 'ogg', 'mp4', 'aac', 'flac'] }],
  });
  if (Array.isArray(selected)) return selected;
  return typeof selected === 'string' ? [selected] : [];
}

/** Transcribes an audio file via the backend. Throws in plain browser dev. */
export async function transcribeAudioFile(
  path: string,
  speakerLabels?: boolean,
): Promise<FileTranscriptionResult> {
  if (!isTauri()) throw new Error('File transcription runs in the app, not the browser');
  return invoke<FileTranscriptionResult>('transcribe_audio_file', {
    path,
    speakerLabels: speakerLabels ?? null,
  });
}

/** Transcribes browser-captured 16k mono samples (Record tab). Throws in plain browser dev. */
export async function transcribeRecordedSamples(samples: number[]): Promise<FileTranscriptionResult> {
  if (!isTauri()) throw new Error('Transcription runs in the app, not the browser');
  return invoke<FileTranscriptionResult>('transcribe_samples', { samples });
}

/** Downloads audio from a URL and transcribes it. Throws in plain browser dev. */
export async function transcribeAudioUrl(
  url: string,
  speakerLabels?: boolean,
): Promise<FileTranscriptionResult> {
  if (!isTauri()) throw new Error('URL transcription runs in the app, not the browser');
  return invoke<FileTranscriptionResult>('transcribe_audio_url', {
    url,
    speakerLabels: speakerLabels ?? null,
  });
}

/** Re-runs only the speaker-label pass for a previous transcription, reusing
 * its segments — no re-download, no re-transcription. The staged file must
 * still exist. Throws in plain browser dev. */
export async function relabelTranscription(
  path: string,
  segments: TranscriptionSegment[],
  audioSecs: number,
): Promise<FileTranscriptionResult> {
  if (!isTauri()) throw new Error('Labeling runs in the app, not the browser');
  return invoke<FileTranscriptionResult>('relabel_transcription', {
    path,
    segments,
    audio_secs: audioSecs,
  });
}

/** Whether the diarization GGUF is already on disk. False in browser dev. */
export async function diarizationModelStatus(): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>('diarization_model_status');
}

/** Downloads the diarization weights with SHA-256 verification. Idempotent
 * overwrite. Throws in plain browser dev. */
export async function downloadDiarizationModel(): Promise<void> {
  if (!isTauri()) throw new Error('Model download runs in the app, not the browser');
  await invoke('download_diarization_model');
}

/** Subscribes to `workspace:transcribe-progress`. No-op unlisten in browser dev. */
export async function listenTranscribeProgress(
  onProgress: (progress: TranscribeProgress) => void,
): Promise<() => void> {
  if (!isTauri()) return () => {};
  return listen<TranscribeProgress>('workspace:transcribe-progress', (event) => {
    onProgress(event.payload);
  });
}


