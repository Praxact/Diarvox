import { invoke } from '@tauri-apps/api/core';

/** UI-side settings shape (frontend types — mirrors Rust serde camelCase). */
export type LanguageOption = 'auto' | 'en' | 'es' | 'fr' | 'de' | 'ja' | 'zh' | 'it' | 'pt' | 'ru' | 'ko' | 'hi' | 'ar';
export type DtypeOption = 'f32' | 'f16' | 'bf16';
export type WhisperProviderOption = 'local' | 'groq' | 'openai' | 'openrouter';

export interface DictationSettings {
  hotkey: string; // e.g. "Ctrl+Alt"
  language: LanguageOption;
  micDeviceId: string; // "default" or cpal device id
  dtype: DtypeOption;
  launchAtStartup: boolean;
  restoreClipboard: boolean;
  maxTokens: number;
  visualizerColor: string; // hex color for wave visualizer
  visualizerBackground: string; // hex color for visualizer background
  initialPrompt: string; // domain hint for whisper, empty = no prompt
  whisperModel: string; // e.g. "ggml-base.en.bin" under models/
  whisperProvider: WhisperProviderOption; // local vs cloud
}

export const DEFAULT_SETTINGS: DictationSettings = {
  hotkey: 'Ctrl+Alt',
  language: 'en',
  micDeviceId: 'default',
  dtype: 'f32',
  launchAtStartup: true,
  restoreClipboard: true,
  maxTokens: 256,
  visualizerColor: '#E67E22',
  visualizerBackground: '#050507',
  initialPrompt: '',
  whisperModel: 'ggml-base.en.bin',
  whisperProvider: 'local',
};

/** Matches the Rust `DictationSettings` (serde camelCase over invoke). */
export type DictationSettingsPayload = {
  hotkey: string;
  language: string;
  micDeviceId: string | null;
  dtype: string;
  launchAtStartup: boolean;
  restoreClipboard: boolean;
  maxTokens: number;
  visualizerColor: string;
  visualizerBackground: string;
  initialPrompt: string;
  whisperModel: string;
  whisperProvider: string;
};

export const DEFAULT_SETTINGS_PAYLOAD: DictationSettingsPayload = {
  hotkey: 'Ctrl+Alt',
  language: 'en',
  micDeviceId: null,
  dtype: 'f32',
  launchAtStartup: false,
  restoreClipboard: true,
  maxTokens: 256,
  visualizerColor: '#E67E22',
  visualizerBackground: '#050507',
  initialPrompt: '',
  whisperModel: 'ggml-base.en.bin',
  whisperProvider: 'local',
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
    if (out.hotkey === 'Ctrl+Win') out = { ...out, hotkey: 'Ctrl+Alt' as string };
    if ((out as unknown as { language: string }).language === 'auto')
      out = { ...out, language: 'en' };
    if (out.initialPrompt === BAD_PROMPT) out = { ...out, initialPrompt: '' };
    if (!(out as unknown as { whisperProvider: string }).whisperProvider)
      out = { ...out, whisperProvider: 'local' };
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
export async function saveSettings(settings: DictationSettingsPayload): Promise<void> {
  if (isTauri()) {
    await invoke('save_settings', { settings });
  } else {
    localStorage.setItem(LS_KEY, JSON.stringify(settings));
  }
}

/** Lists cpal input devices (Tauri only; empty in browser). */
export async function getDevices(): Promise<string[]> {
  if (!isTauri()) return [];
  return invoke<string[]>('get_devices');
}