import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import defaultLlmPrompt from '../../shared/prompts/cleanup-llm-prompt.txt?raw';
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

/** Browser-dev fallback list; the Tauri build loads the full bundled catalog
 *  from the backend. */
export const FALLBACK_LLM_PROVIDER_IDS = [
  'local',
  'openai',
  'azure',
  'anthropic',
  'gcp.gemini',
  'xai',
  'deepseek',
  'mistral',
  'groq',
  'cohere',
  'perplexity',
  'together',
  'openrouter',
  'huggingface',
  'hyperbolic',
  'mira',
  'venice',
  'doubleword',
  'zai',
  'minimax',
  'moonshot',
  'xiaomimimo',
] as const;

export type LlmProviderId = (typeof FALLBACK_LLM_PROVIDER_IDS)[number];
/** Provider id saved in settings; any catalog id is valid, not only the fallback. */
export type LlmProviderOption = string;

const LLM_PROVIDER_ID_PATTERN = /^[a-z0-9][a-z0-9._-]{0,63}$/;

/** Keeps a saved catalog id instead of resetting it to `local`. */
export function isLlmProviderId(value: string): boolean {
  return (
    (FALLBACK_LLM_PROVIDER_IDS as readonly string[]).includes(value) ||
    LLM_PROVIDER_ID_PATTERN.test(value)
  );
}

export type HotkeyModeOption = 'hold' | 'toggle';
export type ComputeOption = 'auto' | 'cpu' | 'gpu';

/** Default cleanup prompt. Shared with Rust at `shared/prompts/cleanup-llm-prompt.txt`. */
export const DEFAULT_LLM_PROMPT = defaultLlmPrompt;

export const LLM_PROMPT_MAX_CHARS = 8000;
export const LLM_MAX_TOKENS_MIN = 256;
export const LLM_MAX_TOKENS_MAX = 4096;
export const LLM_TEMPERATURE_MIN = 0;
export const LLM_TEMPERATURE_MAX = 2;

export interface OverlayPosition {
  x: number;
  y: number;
}

/** Matches the Rust `MeetingSpeakerMode` (serde camelCase over invoke). */
export type MeetingSpeakerMode = 'diarized' | 'participant';

export interface DictationSettings {
  hotkey: string; // e.g. "Ctrl+Alt"
  hotkeyMode: HotkeyModeOption; // 'hold' (press-and-hold) or 'toggle' (press again to stop)
  micDeviceId: string; // "default" or cpal device id
  dtype: DtypeOption;
  launchAtStartup: boolean;
  restoreClipboard: boolean;
  maxTokens: number;
  llmCleanupEnabled: boolean; // optional post-transcription cleanup
  llmProvider: LlmProviderOption; // local or a supported cloud vendor
  llmModel: string; // provider model id; empty until chosen
  llmBaseUrl: string; // endpoint for the local provider or Azure OpenAI
  llmPrompt: string; // system prompt for cleanup
  llmMaxTokens: number; // output token cap for cleanup
  llmTemperature: number; // cleanup sampling temperature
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
  meetingSpeakers: MeetingSpeakerMode; // meeting page: diarized speakers or one Participant label
  meetingConsentAck: boolean; // persisted acknowledgement; each meeting still requires the checkbox
  dictationEchoCancellation: boolean; // reduce speaker echo picked up during dictation
}

export const DEFAULT_SETTINGS: DictationSettings = {
  hotkey: 'Ctrl+Alt',
  hotkeyMode: 'hold',
  micDeviceId: 'default',
  dtype: 'f32',
  launchAtStartup: true,
  restoreClipboard: true,
  maxTokens: 256,
  llmCleanupEnabled: false,
  llmProvider: 'local',
  llmModel: '',
  llmBaseUrl: 'http://localhost:11434/v1',
  llmPrompt: DEFAULT_LLM_PROMPT,
  llmMaxTokens: 4096,
  llmTemperature: 0,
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
  meetingSpeakers: 'diarized',
  meetingConsentAck: false,
  dictationEchoCancellation: true,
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
  llmCleanupEnabled: boolean;
  llmProvider: string;
  llmModel: string;
  llmBaseUrl: string;
  llmPrompt: string;
  llmMaxTokens: number;
  llmTemperature: number;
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
  meetingSpeakers: MeetingSpeakerMode;
  meetingConsentAck: boolean;
  dictationEchoCancellation: boolean;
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
    if (out.meetingSpeakers !== 'diarized' && out.meetingSpeakers !== 'participant')
      out = { ...out, meetingSpeakers: 'diarized' };
    if (typeof (out as unknown as { llmCleanupEnabled: unknown }).llmCleanupEnabled !== 'boolean')
      out = { ...out, llmCleanupEnabled: false };
    if (typeof out.llmProvider !== 'string' || !isLlmProviderId(out.llmProvider))
      out = { ...out, llmProvider: 'local' };
    if (typeof out.llmModel !== 'string') out = { ...out, llmModel: '' };
    if (typeof out.llmBaseUrl !== 'string' || !out.llmBaseUrl.trim())
      out = { ...out, llmBaseUrl: DEFAULT_SETTINGS.llmBaseUrl };
    if (typeof out.llmPrompt !== 'string' || !out.llmPrompt.trim())
      out = { ...out, llmPrompt: DEFAULT_LLM_PROMPT };
    if (
      typeof out.llmMaxTokens !== 'number' ||
      !Number.isInteger(out.llmMaxTokens) ||
      out.llmMaxTokens < LLM_MAX_TOKENS_MIN ||
      out.llmMaxTokens > LLM_MAX_TOKENS_MAX
    )
      out = { ...out, llmMaxTokens: DEFAULT_SETTINGS.llmMaxTokens };
    if (
      typeof out.llmTemperature !== 'number' ||
      !Number.isFinite(out.llmTemperature) ||
      out.llmTemperature < LLM_TEMPERATURE_MIN ||
      out.llmTemperature > LLM_TEMPERATURE_MAX
    )
      out = { ...out, llmTemperature: DEFAULT_SETTINGS.llmTemperature };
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

export interface HealthModelInfo {
  file: string;
  label: string;
  params: string;
  size_mb: number;
  hint: string;
  is_downloaded: boolean;
  /** True when an installed resource copy exists (read-only in packages). */
  is_bundled?: boolean;
  /** True when a writable downloaded copy exists and may be deleted. */
  can_delete?: boolean;
  capability: 'ok' | 'tight' | 'insufficientMemory' | 'notDownloaded';
  capability_hint: string | null;
}

export interface HealthSnapshot {
  provider: string;
  model: string;
  model_downloaded: boolean;
  /** Catalog row for the selected local model. Null for cloud or an unknown id. */
  model_info?: HealthModelInfo | null;
  mic: string | null;
  key_present: boolean;
  /** Optional cleanup stage; reported even when disabled. */
  llm_cleanup_enabled: boolean;
  llm_provider: string;
  llm_model: string;
  llm_key_present: boolean;
  /** True when cleanup is disabled, or enabled with usable settings and key. */
  llm_ready: boolean;
  cli_present: boolean;
  hotkey: string;
  hotkey_mode: string;
  /** Listener failure blocking the hotkey, or null when it is working. */
  hotkey_error?: string | null;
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
  /** STT output before cleanup. */
  raw_transcript: string;
  /** Final output: cleaned text when cleanup applied, otherwise raw text. */
  transcript: string;
  cleanup_enabled: boolean;
  cleanup_applied: boolean;
  /** Sanitized reason cleanup fell back to the raw transcript. */
  cleanup_warning: string | null;
  stt_latency_ms: number;
  cleanup_latency_ms: number;
}

export interface LlmModelOption {
  id: string;
  label: string;
  contextWindow: number | null;
  maxOutputTokens: number | null;
}

/** Wire a cleanup provider speaks, as reported by the backend catalog. */
export type LlmProviderFormat =
  | 'local'
  | 'openAiCompatible'
  | 'anthropicCompatible'
  | 'geminiNative'
  | 'azure';

export type LlmProviderCategory = 'local' | 'popular' | 'cloud';

/** One row of the backend cleanup provider catalog. */
export interface LlmProviderInfo {
  id: string;
  name: string;
  format: LlmProviderFormat;
  requiresKey: boolean;
  envHint: string | null;
  docUrl: string | null;
  baseUrl: string;
  modelCount: number;
  category: LlmProviderCategory;
  sharesKeyWithStt: boolean;
}

export interface CatalogRefresh {
  providerCount: number;
  generatedAt: string;
  source: string;
}

let llmProvidersPromise: Promise<LlmProviderInfo[]> | null = null;

/** Every cleanup provider in display order; empty in browser dev. The promise
 * is cached so simultaneous mounts trigger one invoke. */
export async function listLlmProviders(): Promise<LlmProviderInfo[]> {
  if (!isTauri()) return [];
  llmProvidersPromise ??= invoke<LlmProviderInfo[]>('list_llm_providers').catch(
    (error) => {
      llmProvidersPromise = null;
      throw error;
    },
  );
  return llmProvidersPromise;
}

/** Downloads and validates the Models.dev catalog. The refreshed catalog is
 * used after the next app restart. Desktop only. */
export async function refreshLlmProviderCatalog(): Promise<CatalogRefresh> {
  if (!isTauri()) {
    throw new Error('Provider refresh is available in the desktop app.');
  }
  return invoke<CatalogRefresh>('refresh_llm_provider_catalog');
}

export interface LlmTestConfig {
  provider: LlmProviderOption;
  model: string;
  baseUrl: string;
  prompt: string;
  maxTokens: number;
  temperature: number;
}

export interface LlmTestResult {
  cleaned: string;
  latencyMs: number;
  provider: LlmProviderOption;
  model: string;
}

const LLM_BROWSER_ERROR =
  'LLM cleanup settings are available in the desktop app, not the browser';

/** Active text models Rig's catalog lists for a provider; empty in browser dev. */
export async function listLlmModels(provider: LlmProviderOption): Promise<LlmModelOption[]> {
  if (!isTauri()) return [];
  return invoke<LlmModelOption[]>('list_llm_models', { provider });
}

export interface LlmKeyStatusResult {
  hasKey: boolean;
  /** Last four characters of the stored key; null when absent or too short to hint. */
  lastFour: string | null;
}

/** Whether an LLM key is stored and its last-four hint. Never returns the key itself. Throws in browser dev. */
export async function getLlmKeyStatus(
  provider: LlmProviderOption,
): Promise<LlmKeyStatusResult> {
  if (!isTauri()) throw new Error(LLM_BROWSER_ERROR);
  return invoke<LlmKeyStatusResult>('get_llm_key_status', { provider });
}

/** Stores or deletes an LLM key in the OS keychain. Empty key deletes. Throws in browser dev. */
export async function setLlmKey(provider: LlmProviderOption, key: string): Promise<void> {
  if (!isTauri()) throw new Error(LLM_BROWSER_ERROR);
  await invoke('set_llm_key', { provider, key });
}

export interface ProviderKeyChangedEvent {
  provider: string;
  hasKey: boolean;
  /** Last four characters of the stored key, or null when no key is stored. */
  lastFour?: string | null;
}

/** Shared provider key was saved or deleted. No-op unlisten in browser dev. */
export async function listenProviderKeyChanged(
  handler: (event: ProviderKeyChangedEvent) => void,
): Promise<() => void> {
  if (!isTauri()) return () => {};
  return listen<ProviderKeyChangedEvent>('provider-key:changed', (event) =>
    handler(event.payload),
  );
}

/** Runs cleanup on the fixed sample. Throws in plain browser dev. */
export async function testLlmCleanup(config: LlmTestConfig): Promise<LlmTestResult> {
  if (!isTauri()) throw new Error('Cleanup tests run in the app, not the browser');
  return invoke<LlmTestResult>('test_llm_cleanup', { config });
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

export interface CloudSttModel {
  /** Provider model ID, e.g. `gpt-transcribe`. */
  id: string;
  /** ISO date the provider retires it, when announced. */
  shutdown_date: string | null;
}

export interface CloudSttModelList {
  models: CloudSttModel[];
  /** Why discovery failed, when it did. A missing key is not an error. */
  error: string | null;
}

/** Speech-to-text models the saved key can use right now. Discovery also
 * widens the backend allow-list. Empty in plain browser dev. */
export async function listCloudSttModels(provider: string): Promise<CloudSttModelList> {
  if (!isTauri()) return { models: [], error: null };
  return invoke<CloudSttModelList>('list_cloud_stt_models', { provider });
}

export interface LocalModelTestResult {
  /** What the selected model heard in the bundled probe clip. */
  transcript: string;
  /** True when the transcript resembles the probe's known-good reference. */
  matches_reference: boolean;
  latency_ms: number;
}

/** Transcribes the bundled sample with the selected local model. Throws in
 * plain browser dev. */
export async function testLocalModel(file: string): Promise<LocalModelTestResult> {
  if (!isTauri()) throw new Error('Model tests run in the app, not the browser');
  return invoke<LocalModelTestResult>('test_local_model', { file });
}

/** Deletes the downloaded copy of a local model. Bundled copies are read-only. */
export async function deleteWhisperModel(file: string): Promise<void> {
  if (!isTauri()) throw new Error('Model deletion runs in the app, not the browser');
  await invoke('delete_whisper_model', { file });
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
  /** Linked recording under `recordings/` when audio was kept for this entry. */
  recording_id?: string | null;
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

/** Resolves a retained recording to a WebView-playable asset URL. */
export async function recordingAssetUrl(recordingId: string): Promise<string> {
  if (!isTauri()) throw new Error('Recording playback runs in the app, not the browser');
  const path = await invoke<string>('recording_path', { recordingId });
  return convertFileSrc(path);
}

/** Copies text to the OS clipboard. No-op in browser dev. */
export async function copyText(text: string): Promise<void> {
  if (!isTauri()) return;
  await invoke('copy_text', { text });
}

/** Meeting capture IPC (Phase 3). */
export interface MeetingStatus {
  active: boolean;
  elapsed_secs: number;
  system_level: number;
  mic_level: number;
  keep_audio: boolean;
}

export interface MeetingStatusEvent {
  state: string;
  message: string | null;
}

export interface MeetingLevelEvent {
  system: number;
  mic: number;
}

export interface MeetingSegment {
  start_secs: number;
  end_secs: number;
  speaker: string;
  text: string;
}

/** Metadata for a recording retained under `recordings/`. */
export interface SavedRecording {
  id: string;
  path: string;
  size_bytes: number;
}

export interface MeetingResult {
  transcript: string;
  segments: MeetingSegment[];
  audio_secs: number;
  latency_ms: number;
  channel_count: number;
  speaker_count: number;
  label_error: string | null;
  recording?: SavedRecording | null;
  recording_error?: string | null;
}

/** Starts dual-channel meeting capture. Throws in plain browser dev. */
export async function meetingStart(
  consentAck: boolean,
  speakers: MeetingSpeakerMode,
  keepAudio: boolean,
): Promise<MeetingStatus> {
  if (!isTauri()) throw new Error('Meeting capture runs in the app, not the browser');
  return invoke<MeetingStatus>('meeting_start', {
    consentAck,
    speakers,
    keepAudio,
  });
}

/** Stops capture and returns the merged transcript. Throws in plain browser dev. */
export async function meetingStop(): Promise<MeetingResult> {
  if (!isTauri()) throw new Error('Meeting transcription runs in the app, not the browser');
  return invoke<MeetingResult>('meeting_stop');
}

/** Stops capture and deletes the spools without transcribing. No-op in browser dev. */
export async function meetingCancel(): Promise<void> {
  if (!isTauri()) return;
  await invoke('meeting_cancel');
}

/** Current capture state; inactive in browser dev. */
export async function meetingStatus(): Promise<MeetingStatus> {
  if (!isTauri()) {
    return {
      active: false,
      elapsed_secs: 0,
      system_level: 0,
      mic_level: 0,
      keep_audio: false,
    };
  }
  return invoke<MeetingStatus>('meeting_status');
}

/** Subscribes to `meeting:status`. No-op unlisten in browser dev. */
export async function listenMeetingStatus(
  onStatus: (event: MeetingStatusEvent) => void,
): Promise<() => void> {
  if (!isTauri()) return () => {};
  return listen<MeetingStatusEvent>('meeting:status', (event) => {
    onStatus(event.payload);
  });
}

/** Subscribes to `meeting:level`. No-op unlisten in browser dev. */
export async function listenMeetingLevel(
  onLevel: (event: MeetingLevelEvent) => void,
): Promise<() => void> {
  if (!isTauri()) return () => {};
  return listen<MeetingLevelEvent>('meeting:level', (event) => {
    onLevel(event.payload);
  });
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

/** Record-tab transcription plus any retained audio outcome. */
export interface RecordTranscriptionResult extends FileTranscriptionResult {
  recording: SavedRecording | null;
  recording_error: string | null;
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

/** Transcribes browser-captured 16k mono samples (Record tab), optionally saving a mono WAV. Throws in plain browser dev. */
export async function transcribeRecordedSamples(
  samples: number[],
  keepAudio: boolean,
): Promise<RecordTranscriptionResult> {
  if (!isTauri()) throw new Error('Transcription runs in the app, not the browser');
  return invoke<RecordTranscriptionResult>('transcribe_samples', { samples, keepAudio });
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

/** Whether this build has a native diarization sidecar. False in browser dev
 * and builds without a native sidecar. */
export async function diarizationSupported(): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>('diarization_supported');
}

/** Whether the diarization GGUF is already on disk. False in browser dev. */
export async function diarizationModelStatus(): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>('diarization_model_status');
}

export interface SpeakerLabelAvailability {
  ready: boolean;
  reason: string | null;
}

/** Whether the active provider/model can produce speaker labels, plus the
 * user-facing reason when it cannot. Browser dev reports unavailable. */
export async function speakerLabelAvailability(
  provider: string,
  model: string,
): Promise<SpeakerLabelAvailability> {
  if (!isTauri()) {
    return {
      ready: false,
      reason: 'Speaker labels are available in the desktop app.',
    };
  }
  return invoke<SpeakerLabelAvailability>('speaker_label_availability', { provider, model });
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

/** Result of one update check against the release-published manifest. */
export interface UpdateCheck {
  currentVersion: string
  latestVersion: string
  updateAvailable: boolean
  downloadUrl: string | null
  alternateDownloadUrl: string | null
  notesUrl: string | null
  date: string | null
}

/** Checks the release manifest on the backend. Browser dev reports none. */
export async function checkForUpdate(): Promise<UpdateCheck | null> {
  if (!isTauri()) return null
  return invoke<UpdateCheck>('check_for_update')
}

/** Opens an https link in the system browser; new tab in browser dev. */
export async function openExternalUrl(url: string): Promise<void> {
  if (!isTauri()) {
    window.open(url, '_blank', 'noopener,noreferrer')
    return
  }
  await openUrl(url)
}


