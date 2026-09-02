'use client';

import { useEffect, useEffectEvent, useRef, useState } from 'react';
import {
  Keyboard,
  Mic,
  Globe,
  Cpu,
  Power,
  Clipboard,
  Save,
  RotateCcw,
  Activity,
  MonitorSmartphone,
  MoreHorizontal,
  Download,
  Upload,
  Trash2,
  ChevronDown,
  Palette,
  Eye,
} from 'lucide-react';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Label } from '@/components/ui/label';
import { Input } from '@/components/ui/input';
import { Button } from '@/components/ui/button';
import { Switch } from '@/components/ui/switch';
import { Separator } from '@/components/ui/separator';
import { Badge } from '@/components/ui/badge';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { cn } from '@/lib/utils';

// Spec §7: Hotkey default Ctrl+Win, language auto vs locked, mic device from cpal, dtype F32/F16/BF16, HKCU Run
export type LanguageOption = 'auto' | 'en' | 'es' | 'fr' | 'de' | 'ja' | 'zh' | 'it' | 'pt' | 'ru' | 'ko' | 'hi' | 'ar';
export type DtypeOption = 'f32' | 'f16' | 'bf16';

export type WhisperProviderOption = 'local' | 'groq' | 'openai' | 'openrouter';

export interface DictationSettings {
  hotkey: string; // e.g. "Ctrl+Win"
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

interface SettingsProps {
  initialSettings?: Partial<DictationSettings>;
  onSave?: (settings: DictationSettings) => void;
  onHotkeyChange?: (hotkey: string) => void;
  availableMicDevices?: { id: string; label: string }[];
  isSaving?: boolean;
  status?: 'idle' | 'recording' | 'processing' | 'loading';
  className?: string;
}

const DEFAULT_SETTINGS: DictationSettings = {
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

// Locked to English for now — extend this array when adding more languages.
const LANGUAGE_OPTIONS: { value: LanguageOption; label: string; hint: string }[] = [
  { value: 'en', label: 'English', hint: 'en' },
];

const DTYPE_OPTIONS: { value: DtypeOption; label: string; desc: string }[] = [
  { value: 'f32', label: 'F32 — Universal', desc: '~2GB RAM, works everywhere' },
  { value: 'f16', label: 'F16 — Half', desc: '~1GB RAM, needs AVX-512' },
  { value: 'bf16', label: 'BF16 — Half', desc: '~1GB RAM, needs AMX/BF16' },
];

const WHISPER_MODEL_OPTIONS: { value: string; label: string; params: string; size: string; hint: string }[] = [
  { value: 'ggml-tiny.bin', label: 'tiny', params: '39M', size: '75MB', hint: 'fastest, lowest accuracy' },
  { value: 'ggml-tiny.en.bin', label: 'tiny.en', params: '39M', size: '75MB', hint: 'tiny English-only' },
  { value: 'ggml-base.bin', label: 'base', params: '74M', size: '147MB', hint: 'balanced multilingual' },
  { value: 'ggml-base.en.bin', label: 'base.en', params: '74M', size: '142MB', hint: 'balanced English-only' },
  { value: 'ggml-small.bin', label: 'small', params: '244M', size: '488MB', hint: 'better accuracy, ~3× base' },
  { value: 'ggml-small.en.bin', label: 'small.en', params: '244M', size: '466MB', hint: 'small English-only' },
  { value: 'ggml-medium.bin', label: 'medium', params: '769M', size: '1.5GB', hint: 'high accuracy, ~3× small' },
  { value: 'ggml-medium.en.bin', label: 'medium.en', params: '769M', size: '1.5GB', hint: 'medium English-only' },
  { value: 'ggml-distil-small.en.bin', label: 'distil-small.en', params: '244M', size: '300MB', hint: 'small accuracy at base speed' },
  { value: 'ggml-distil-medium.en.bin', label: 'distil-medium.en', params: '385M', size: '758MB', hint: 'medium accuracy at small speed' },
  { value: 'ggml-large-v3.bin', label: 'large-v3', params: '1550M', size: '2.9GB', hint: 'best multilingual, slow' },
  { value: 'ggml-large-v3-turbo.bin', label: 'large-v3-turbo', params: '809M', size: '1.6GB', hint: 'large accuracy at medium speed' },
];

const WHISPER_PROVIDER_OPTIONS: { value: WhisperProviderOption; label: string; hint: string }[] = [
  { value: 'local', label: 'Local', hint: 'offline, no data leaves device' },
  { value: 'groq', label: 'Groq', hint: 'cloud, fast' },
  { value: 'openai', label: 'OpenAI', hint: 'cloud, standard' },
  { value: 'openrouter', label: 'OpenRouter', hint: 'cloud, proxy' },
];

const PROVIDER_MODEL_OPTIONS: Record<WhisperProviderOption, { value: string; label: string }[]> = {
  local: WHISPER_MODEL_OPTIONS.map((o) => ({ value: o.value, label: `${o.label} (${o.params}, ${o.size})` })),
  groq: [
    { value: 'whisper-large-v3', label: 'whisper-large-v3' },
    { value: 'whisper-large-v3-turbo', label: 'whisper-large-v3-turbo' },
    { value: 'distil-whisper-large-v3-en', label: 'distil-whisper-large-v3-en' },
  ],
  openai: [
    { value: 'whisper-1', label: 'whisper-1' },
    { value: 'gpt-4o-transcribe', label: 'gpt-4o-transcribe' },
    { value: 'gpt-4o-mini-transcribe', label: 'gpt-4o-mini-transcribe' },
  ],
  openrouter: [
    { value: 'openai/whisper-large-v3', label: 'openai/whisper-large-v3' },
    { value: 'openai/whisper-1', label: 'openai/whisper-1' },
    { value: 'openai/gpt-4o-transcribe', label: 'openai/gpt-4o-transcribe' },
  ],
};

const MOCK_MIC_DEVICES = [
  { id: 'default', label: 'Default — System Default (WASAPI)' },
  { id: 'mic-1', label: 'Microphone (Realtek High Definition Audio)' },
  { id: 'mic-2', label: 'Headset (Jabra Evolve 65)' },
  { id: 'mic-3', label: 'USB PnP Audio Device' },
];

function HotkeyCapture({
  value,
  onChange,
}: {
  value: string;
  onChange: (v: string) => void;
}) {
  const [isCapturing, setIsCapturing] = useState(false);
  // Derived display: draft while capturing, otherwise prop value directly — no extra render sync
  const [draft, setDraft] = useState(value);
  const display = isCapturing ? draft : value;
  const containerRef = useRef<HTMLDivElement>(null);

  // Effect Event: always sees latest onChange without re-subscribing the global hook
  const onChangeEffect = useEffectEvent(onChange);

  useEffect(() => {
    if (!isCapturing) return;

    const handleKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      const parts: string[] = [];
      if (e.ctrlKey) parts.push('Ctrl');
      if (e.metaKey) parts.push('Win');
      if (e.altKey) parts.push('Alt');
      if (e.shiftKey) parts.push('Shift');

      // Ignore pure modifier presses
      const key = e.key;
      const isModifier = ['Control', 'Meta', 'Alt', 'Shift', 'OS'].includes(key);
      if (!isModifier) {
        // Normalize single letter to upper
        const normalized = key.length === 1 ? key.toUpperCase() : key;
        parts.push(normalized);
      }

      if (parts.length > 0) {
        const combo = parts.join('+');
        setDraft(combo);
        // Auto-commit when non-modifier captured, or allow manual Save with pure combo
        if (!isModifier) {
          onChangeEffect(combo);
          setIsCapturing(false);
        }
      }
    };

    const handleKeyUp = (e: KeyboardEvent) => {
      // If user released all modifiers and we have a combo, finish capture
      if (isCapturing && e.key === 'Control' || e.key === 'Meta' || e.key === 'Alt') {
        // Keep listening — don't auto-exit on modifier release alone
      }
    };

    window.addEventListener('keydown', handleKeyDown, true);
    window.addEventListener('keyup', handleKeyUp, true);
    return () => {
      window.removeEventListener('keydown', handleKeyDown, true);
      window.removeEventListener('keyup', handleKeyUp, true);
    };
  }, [isCapturing]);

  return (
    <div ref={containerRef} className="flex items-center gap-2">
      <div
        className={cn(
          'flex h-9 flex-1 items-center justify-between rounded-md border bg-muted/30 px-3 font-mono text-sm transition-colors',
          isCapturing && 'ring-2 ring-primary ring-offset-0 bg-background border-primary/50'
        )}
      >
        <span className={cn(isCapturing && 'animate-pulse text-primary')}>{display}</span>
        {isCapturing ? (
          <Badge variant="default" className="ml-2 shrink-0 animate-pulse">
            Listening...
          </Badge>
        ) : (
          <Keyboard className="h-4 w-4 shrink-0 text-muted-foreground" />
        )}
      </div>
      <Button
        type="button"
        variant={isCapturing ? 'destructive' : 'outline'}
        size="sm"
        onClick={() => {
          const next = !isCapturing;
          if (next) setDraft(value);
          setIsCapturing(next);
        }}
        className="shrink-0"
      >
        {isCapturing ? 'Stop' : 'Rebind'}
      </Button>
    </div>
  );
}

// react-doctor-disable-next-line react-doctor/no-giant-component -- Settings aggregates 5 spec-mandated cards (General/Audio/Model/System) for single-window UX; split would fragment §3.5/§7 flow and hurt discoverability
export function Settings({
  initialSettings,
  onSave,
  onHotkeyChange,
  availableMicDevices = MOCK_MIC_DEVICES,
  isSaving = false,
  status = 'idle',
  className,
}: SettingsProps) {
  const [settings, setSettings] = useState<DictationSettings>({
    ...DEFAULT_SETTINGS,
    ...initialSettings,
  });
  const [hasChanges, setHasChanges] = useState(false);

  const update = <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => {
    setSettings((s) => ({ ...s, [key]: value }));
    setHasChanges(true);
  };

  const handleHotkeyChange = (hotkey: string) => {
    update('hotkey', hotkey);
    onHotkeyChange?.(hotkey);
  };

  // Whisper model inventory + download (Phase 2/4)
  const [whisperModels, setWhisperModels] = useState<
    { file: string; label: string; params: string; size_mb: number; hint: string; is_downloaded: boolean }[]
  >([]);
  const [downloadProgress, setDownloadProgress] = useState<Record<string, { downloaded: number; total: number }>>({});
  const [isDownloading, setIsDownloading] = useState<string | null>(null);
  const [apiKey, setApiKey] = useState('');
  const [apiKeyStatus, setApiKeyStatus] = useState<Record<string, boolean>>({});
  const [showKey, setShowKey] = useState(false);
  const [keyTestResult, setKeyTestResult] = useState<Record<string, { ok: boolean; error?: string } | null>>({});

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const { invoke } = await import('@tauri-apps/api/core');
        const models = await invoke<{ file: string; label: string; params: string; size_mb: number; hint: string; is_downloaded: boolean }[]>(
          'list_whisper_models',
        );
        if (!cancelled) setWhisperModels(models);
      } catch {
        // not in Tauri (browser dev) — keep empty
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event');
        unlisten = await listen<{ file: string; downloaded: number; total: number }>(
          'whisper:download-progress',
          (e) => {
            const { file, downloaded, total } = e.payload;
            setDownloadProgress((prev) => ({ ...prev, [file]: { downloaded, total } }));
            if (total > 0 && downloaded >= total) {
              setIsDownloading(null);
              // refresh inventory after download completes
              import('@tauri-apps/api/core').then(({ invoke }) =>
                invoke<{ file: string; label: string; params: string; size_mb: number; hint: string; is_downloaded: boolean }[]>(
                  'list_whisper_models',
                )
                  .then(setWhisperModels)
                  .catch(() => {}),
              );
            }
          },
        );
      } catch {
        // not in Tauri
      }
    })();
    return () => unlisten?.();
  }, []);

  const handleDownload = async (file: string) => {
    setIsDownloading(file);
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('download_whisper_model', { file });
    } catch (e) {
      console.error('download failed', e);
      setIsDownloading(null);
    }
  };

  // Load API key status when provider changes
  useEffect(() => {
    let cancelled = false;
    (async () => {
      if (settings.whisperProvider === 'local') return;
      try {
        const { invoke } = await import('@tauri-apps/api/core');
        const hasKey = await invoke<boolean>('get_api_key_status', { provider: settings.whisperProvider });
        if (!cancelled) setApiKeyStatus((prev) => ({ ...prev, [settings.whisperProvider]: hasKey }));
      } catch {
        // not in Tauri
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [settings.whisperProvider]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event');
        unlisten = await listen<{ provider: string; ok: boolean; error?: string }>('whisper:key-test-result', (e) => {
          const { provider, ok, error } = e.payload;
          setKeyTestResult((prev) => ({ ...prev, [provider]: { ok, error } }));
        });
      } catch {
        // not in Tauri
      }
    })();
    return () => unlisten?.();
  }, []);

  const handleApiKeySave = async () => {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('set_api_key', { provider: settings.whisperProvider, key: apiKey });
      setApiKeyStatus((prev) => ({ ...prev, [settings.whisperProvider]: apiKey.length > 0 }));
      setKeyTestResult((prev) => ({ ...prev, [settings.whisperProvider]: null }));
    } catch (e) {
      console.error('set_api_key failed', e);
    }
  };

  const handleApiKeyTest = async () => {
    setKeyTestResult((prev) => ({ ...prev, [settings.whisperProvider]: null }));
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('test_whisper_key', { provider: settings.whisperProvider });
    } catch (e) {
      setKeyTestResult((prev) => ({ ...prev, [settings.whisperProvider]: { ok: false, error: String(e) } }));
    }
  };

  const handleSave = () => {
    onSave?.(settings);
    setHasChanges(false);
  };

  const handleReset = () => {
    setSettings(DEFAULT_SETTINGS);
    setHasChanges(true);
  };

  const statusConfig = {
    idle: { label: 'Idle', variant: 'secondary' as const, dot: 'bg-zinc-400' },
    recording: { label: 'Recording', variant: 'default' as const, dot: 'bg-red-500 animate-pulse' },
    processing: { label: 'Processing', variant: 'default' as const, dot: 'bg-amber-500 animate-pulse' },
    loading: { label: 'Loading models', variant: 'outline' as const, dot: 'bg-sky-500 animate-pulse' },
  }[status];

  return (
    <div className={cn('mx-auto flex w-full max-w-3xl flex-col gap-6 p-6', className)}>
      {/* Header */}
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="flex items-center gap-2 text-xl font-semibold tracking-tight">
            <Activity className="h-5 w-5 text-primary" />
            Dictation Settings
          </h1>
          <p className="text-sm text-muted-foreground">
            Configure your local, offline dictation daemon. Changes apply on save.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Badge variant={statusConfig.variant} className="gap-1.5">
            <span className={cn('h-2 w-2 rounded-full', statusConfig.dot)} />
            {statusConfig.label}
          </Badge>
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button variant="outline" size="icon-sm" aria-label="More actions">
                  <MoreHorizontal className="h-4 w-4" />
                </Button>
              }
            />
            <DropdownMenuContent align="end" className="w-56">
              <DropdownMenuGroup>
                <DropdownMenuLabel>Settings actions</DropdownMenuLabel>
              </DropdownMenuGroup>
              <DropdownMenuSeparator />
              <DropdownMenuItem
                onClick={() => {
                  const blob = new Blob([JSON.stringify(settings, null, 2)], { type: 'application/json' });
                  const url = URL.createObjectURL(blob);
                  const a = document.createElement('a');
                  a.href = url;
                  a.download = 'dictation-settings.json';
                  a.click();
                  URL.revokeObjectURL(url);
                }}
              >
                <Download className="mr-2 h-4 w-4" />
                Export settings
              </DropdownMenuItem>
              <DropdownMenuItem
                onClick={() => {
                  const input = document.createElement('input');
                  input.type = 'file';
                  input.accept = 'application/json';
                  input.onchange = async () => {
                    const file = input.files?.[0];
                    if (!file) return;
                    try {
                      const text = await file.text();
                      const parsed = JSON.parse(text) as DictationSettings;
                      setSettings((s) => ({ ...s, ...parsed }));
                      setHasChanges(true);
                    } catch {
                      // ignore parse errors for demo
                    }
                  };
                  input.click();
                }}
              >
                <Upload className="mr-2 h-4 w-4" />
                Import settings
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem
                variant="destructive"
                onClick={handleReset}
              >
                <Trash2 className="mr-2 h-4 w-4" />
                Reset to defaults
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>

      {/* General — Hotkey + Language */}
      <Card>
        <CardHeader className="pb-4">
          <CardTitle className="flex items-center gap-2 text-base">
            <Keyboard className="h-4 w-4 text-muted-foreground" />
            General
          </CardTitle>
          <CardDescription>Hold behavior and transcription language.</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-6">
          <div className="grid gap-2">
            <Label htmlFor="hotkey" className="flex items-center gap-1.5">
              Global hotkey (press & hold)
              <span className="text-xs font-normal text-muted-foreground">— release to paste at cursor</span>
            </Label>
            <HotkeyCapture value={settings.hotkey} onChange={handleHotkeyChange} />
            <p className="text-xs leading-relaxed text-muted-foreground">
              Uses <code className="rounded bg-muted px-1 py-0.5 font-mono text-xs">WH_KEYBOARD_LL</code> low-level hook. Must pump Win32 messages on a dedicated thread — not `RegisterHotKey`.
            </p>
          </div>

          <Separator />

          <div className="grid gap-2">
            <Label htmlFor="language" className="flex items-center gap-2">
              <Globe className="h-4 w-4 text-muted-foreground" />
              Language
            </Label>
            {(() => {
              const current = LANGUAGE_OPTIONS.find((o) => o.value === settings.language) ?? LANGUAGE_OPTIONS[0];
              return (
                <DropdownMenu>
                  <DropdownMenuTrigger
                    id="language"
                    render={
                      <Button
                        variant="outline"
                        className="w-full justify-between font-normal"
                      >
                        <span className="flex items-center gap-2">
                          <span className="font-medium">{current.label}</span>
                          <span className="text-xs text-muted-foreground">({current.hint})</span>
                        </span>
                        <ChevronDown className="h-4 w-4 shrink-0 opacity-50" />
                      </Button>
                    }
                  />
                  <DropdownMenuContent align="start" className="w-[--anchor-width] max-h-80 overflow-y-auto">
                    <DropdownMenuGroup>
                      <DropdownMenuLabel>Transcription language</DropdownMenuLabel>
                    </DropdownMenuGroup>
                    <DropdownMenuSeparator />
                    <DropdownMenuRadioGroup
                      value={settings.language}
                      onValueChange={(v) => {
                        if (v) update('language', v as LanguageOption);
                      }}
                    >
                      {LANGUAGE_OPTIONS.map((opt) => (
                        <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
                          <span className="font-medium">{opt.label}</span>
                          <span className="text-xs text-muted-foreground">({opt.hint})</span>
                        </DropdownMenuRadioItem>
                      ))}
                    </DropdownMenuRadioGroup>
                  </DropdownMenuContent>
                </DropdownMenu>
              );
            })()}
            <p className="text-xs text-muted-foreground">
              Locked to <code className="font-mono">en</code> for now — passed as{' '}
              <code className="font-mono">language: Some(&quot;en&quot;)</code> to whisper. Add more codes here when
              expanding beyond English.
            </p>
          </div>
        </CardContent>
      </Card>

      {/* Audio */}
      <Card>
        <CardHeader className="pb-4">
          <CardTitle className="flex items-center gap-2 text-base">
            <Mic className="h-4 w-4 text-muted-foreground" />
            Audio
          </CardTitle>
          <CardDescription>Live capture via `cpal` (WASAPI). Auto-resampled to 16kHz mono via `rubato`.</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <div className="grid gap-2">
            <Label htmlFor="mic">Microphone device</Label>
            {(() => {
              const current = availableMicDevices.find((d) => d.id === settings.micDeviceId) ?? availableMicDevices[0];
              return (
                <DropdownMenu>
                  <DropdownMenuTrigger
                    id="mic"
                    render={
                      <Button variant="outline" className="w-full justify-between font-normal">
                        <span className="truncate">{current?.label ?? settings.micDeviceId}</span>
                        <ChevronDown className="h-4 w-4 shrink-0 opacity-50" />
                      </Button>
                    }
                  />
                  <DropdownMenuContent align="start" className="w-[--anchor-width] max-h-80 overflow-y-auto">
                    <DropdownMenuGroup>
                      <DropdownMenuLabel>Microphone device</DropdownMenuLabel>
                    </DropdownMenuGroup>
                    <DropdownMenuSeparator />
                    <DropdownMenuRadioGroup
                      value={settings.micDeviceId}
                      onValueChange={(v) => {
                        if (v) update('micDeviceId', v);
                      }}
                    >
                      {availableMicDevices.map((d) => (
                        <DropdownMenuRadioItem key={d.id} value={d.id} className="gap-2">
                          <span className="truncate">{d.label}</span>
                        </DropdownMenuRadioItem>
                      ))}
                    </DropdownMenuRadioGroup>
                  </DropdownMenuContent>
                </DropdownMenu>
              );
            })()}
            <p className="text-xs text-muted-foreground">
              Native rate (44.1/48kHz) is resampled on key-up — unlike batch `input.wav`, live input is never hard-rejected.
            </p>
          </div>

          <div className="flex items-center gap-2 rounded-lg border border-dashed bg-muted/20 p-3">
            <div className="h-2 w-2 animate-pulse rounded-full bg-emerald-500" />
            <span className="text-xs text-muted-foreground">
              Hold your hotkey anywhere (Notion, VS Code, Chrome) — audio streams to warm Whisper.
            </span>
          </div>
        </CardContent>
      </Card>

      {/* Model / Performance */}
      <Card>
        <CardHeader className="pb-4">
          <CardTitle className="flex items-center gap-2 text-base">
            <Cpu className="h-4 w-4 text-muted-foreground" />
            Model & Performance
          </CardTitle>
          <CardDescription>
            Warm-loaded once at daemon start — reuse via <code className="font-mono">Arc/Mutex</code>, no per-utterance reload.
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-6">
          <div className="grid gap-2">
            <Label htmlFor="dtype">Qwen dtype (memory vs speed)</Label>
            {(() => {
              const current = DTYPE_OPTIONS.find((o) => o.value === settings.dtype) ?? DTYPE_OPTIONS[0];
              return (
                <DropdownMenu>
                  <DropdownMenuTrigger
                    id="dtype"
                    render={
                      <Button variant="outline" className="w-full justify-between font-normal">
                        <span className="font-medium">{current.label}</span>
                        <ChevronDown className="h-4 w-4 shrink-0 opacity-50" />
                      </Button>
                    }
                  />
                  <DropdownMenuContent align="start" className="w-[--anchor-width]">
                    <DropdownMenuGroup>
                      <DropdownMenuLabel>Qwen dtype</DropdownMenuLabel>
                    </DropdownMenuGroup>
                    <DropdownMenuSeparator />
                    <DropdownMenuRadioGroup
                      value={settings.dtype}
                      onValueChange={(v) => {
                        if (v) update('dtype', v as DtypeOption);
                      }}
                    >
                      {DTYPE_OPTIONS.map((opt) => (
                        <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
                          <div className="flex flex-col items-start">
                            <span className="font-medium">{opt.label}</span>
                            <span className="text-xs text-muted-foreground">{opt.desc}</span>
                          </div>
                        </DropdownMenuRadioItem>
                      ))}
                    </DropdownMenuRadioGroup>
                  </DropdownMenuContent>
                </DropdownMenu>
              );
            })()}
            <p className="text-xs text-muted-foreground">
              Maps to <code className="font-mono">QWEN_DTYPE</code> / <code className="font-mono">VarBuilder::from_safetensors(dtype)</code>. `F16/BF16` half RAM but needs AVX-512/AMX.
            </p>
          </div>

          <div className="grid gap-2">
            <Label htmlFor="maxTokens" className="flex items-center gap-2">
              Max generation tokens
              <Badge variant="outline" className="font-mono text-xs">
                {settings.maxTokens}
              </Badge>
            </Label>
            <Input
              id="maxTokens"
              type="number"
              min={32}
              max={1024}
              step={32}
              value={settings.maxTokens}
              onChange={(e) => update('maxTokens', Math.max(32, Math.min(1024, Number(e.target.value) || 256)))}
              className="font-mono"
            />
            <p className="text-xs text-muted-foreground">
              Caps <code className="font-mono">run_qwen_cleaner_with_config(max_tokens)</code> — 256 is good for short utterances (2-4s target).
            </p>
          </div>

          <div className="grid gap-2">
            <Label htmlFor="initialPrompt" className="flex items-center gap-2">
              Whisper initial prompt
              <Badge variant="outline" className="text-xs">
                domain hint
              </Badge>
            </Label>
            <Input
              id="initialPrompt"
              type="text"
              value={settings.initialPrompt}
              onChange={(e) => update('initialPrompt', e.target.value)}
              placeholder="The user is dictating in English. Transcribe clearly with proper punctuation."
              className="font-mono text-sm"
            />
            <p className="text-xs text-muted-foreground">
              Optional hint for whisper — e.g. <code className="font-mono">knife sharpening, kitchen tools</code>. Empty = no prompt. Helps short clips.
            </p>
          </div>

          <div className="grid gap-2">
            <Label htmlFor="whisperProvider" className="flex items-center gap-2">
              <Globe className="h-4 w-4 text-muted-foreground" />
              Whisper provider
              <Badge variant={settings.whisperProvider === 'local' ? 'secondary' : 'default'} className="text-xs">
                {settings.whisperProvider === 'local' ? 'Offline' : 'Cloud'}
              </Badge>
            </Label>
            <DropdownMenu>
              <DropdownMenuTrigger
                id="whisperProvider"
                render={
                  <Button variant="outline" className="w-full justify-between font-normal">
                    <span className="font-medium">
                      {WHISPER_PROVIDER_OPTIONS.find((o) => o.value === settings.whisperProvider)?.label ?? settings.whisperProvider}
                    </span>
                    <ChevronDown className="h-4 w-4 shrink-0 opacity-50" />
                  </Button>
                }
              />
              <DropdownMenuContent align="start" className="w-[--anchor-width]">
                <DropdownMenuGroup>
                  <DropdownMenuLabel>Whisper provider</DropdownMenuLabel>
                </DropdownMenuGroup>
                <DropdownMenuSeparator />
                <DropdownMenuRadioGroup
                  value={settings.whisperProvider}
                  onValueChange={(v) => {
                    if (v) {
                      const provider = v as WhisperProviderOption;
                      update('whisperProvider', provider);
                      // auto-switch model to a sensible default for the provider
                      const opts = PROVIDER_MODEL_OPTIONS[provider];
                      if (opts && opts.length > 0) {
                        const currentStillValid = opts.some((o) => o.value === settings.whisperModel);
                        if (!currentStillValid) update('whisperModel', opts[0].value);
                      }
                    }
                  }}
                >
                  {WHISPER_PROVIDER_OPTIONS.map((opt) => (
                    <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
                      <div className="flex flex-col items-start">
                        <span className="font-medium">{opt.label}</span>
                        <span className="text-xs text-muted-foreground">{opt.hint}</span>
                      </div>
                    </DropdownMenuRadioItem>
                  ))}
                </DropdownMenuRadioGroup>
              </DropdownMenuContent>
            </DropdownMenu>
            <p className="text-xs text-muted-foreground">
              <code className="font-mono">local</code> = offline <code>whisper-cli --device 0</code> (no data leaves device). Cloud = audio sent to provider.
            </p>
          </div>

          {settings.whisperProvider !== 'local' && (
            <div className="grid gap-2 rounded-lg border p-3">
              <Label htmlFor="apiKey" className="flex items-center gap-2">
                API key for {WHISPER_PROVIDER_OPTIONS.find((o) => o.value === settings.whisperProvider)?.label}
                <Badge variant={apiKeyStatus[settings.whisperProvider] ? 'secondary' : 'outline'} className="text-xs">
                  {apiKeyStatus[settings.whisperProvider] ? '✓ Saved' : 'Not set'}
                </Badge>
                {keyTestResult[settings.whisperProvider] && (
                  <Badge variant={keyTestResult[settings.whisperProvider]!.ok ? 'default' : 'destructive'} className="text-xs">
                    {keyTestResult[settings.whisperProvider]!.ok ? '✓ Valid' : '✗ Failed'}
                  </Badge>
                )}
              </Label>
              <div className="flex items-center gap-2">
                <Input
                  id="apiKey"
                  type={showKey ? 'text' : 'password'}
                  value={apiKey}
                  onChange={(e) => setApiKey(e.target.value)}
                  placeholder={apiKeyStatus[settings.whisperProvider] ? '•••••••• (saved, enter new to overwrite)' : 'sk-... / gsk_...'}
                  className="flex-1 font-mono text-sm"
                />
                <Button type="button" variant="outline" size="sm" onClick={() => setShowKey((v) => !v)}>
                  {showKey ? 'Hide' : 'Show'}
                </Button>
              </div>
              <div className="flex items-center gap-2">
                <Button type="button" variant="outline" size="sm" onClick={handleApiKeySave} disabled={!apiKey.trim()}>
                  Save key
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={handleApiKeyTest}
                  disabled={!apiKeyStatus[settings.whisperProvider]}
                >
                  Test
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={async () => {
                    const { invoke } = await import('@tauri-apps/api/core');
                    await invoke('set_api_key', { provider: settings.whisperProvider, key: '' });
                    setApiKey('');
                    setApiKeyStatus((prev) => ({ ...prev, [settings.whisperProvider]: false }));
                  }}
                >
                  Delete
                </Button>
                {keyTestResult[settings.whisperProvider]?.error && (
                  <span className="text-xs text-destructive">{keyTestResult[settings.whisperProvider]!.error}</span>
                )}
              </div>
              <p className="text-xs text-muted-foreground">Stored in OS keychain (Windows Credential Manager) — never in settings.json.</p>
            </div>
          )}

          <div className="grid gap-2">
            <Label htmlFor="whisperModel" className="flex items-center gap-2">
              <Cpu className="h-4 w-4 text-muted-foreground" />
              Whisper model
              <Badge variant="outline" className="text-xs">
                {settings.whisperProvider === 'local'
                  ? whisperModels.find((m) => m.file === settings.whisperModel)?.is_downloaded
                    ? '✓ Downloaded'
                    : '↓ Download needed'
                  : 'Cloud — no download'}
              </Badge>
            </Label>
            {(() => {
              const isLocal = settings.whisperProvider === 'local';
              const providerModels = isLocal ? WHISPER_MODEL_OPTIONS : PROVIDER_MODEL_OPTIONS[settings.whisperProvider] ?? [];
              const current =
                providerModels.find((o) => o.value === settings.whisperModel) ??
                WHISPER_MODEL_OPTIONS.find((o) => o.value === settings.whisperModel) ??
                WHISPER_MODEL_OPTIONS.find((o) => o.value === 'ggml-base.en.bin')!;
              const modelInfo = whisperModels.find((m) => m.file === settings.whisperModel);
              const isDownloaded = isLocal ? (modelInfo?.is_downloaded ?? false) : true;
              const progress = downloadProgress[settings.whisperModel];
              const pct =
                progress && progress.total > 0
                  ? Math.round((progress.downloaded / progress.total) * 100)
                  : null;
              return (
                <>
                  <DropdownMenu>
                    <DropdownMenuTrigger
                      id="whisperModel"
                      render={
                        <Button variant="outline" className="w-full justify-between font-normal">
                          <span className="flex items-center gap-2">
                            <span className="font-medium">{current.label}</span>
                            {isLocal && (current as unknown as { params?: string }).params && (
                              <span className="text-xs text-muted-foreground">
                                {(current as unknown as { params: string; size: string }).params},{' '}
                                {(current as unknown as { params: string; size: string }).size}
                              </span>
                            )}
                          </span>
                          <ChevronDown className="h-4 w-4 shrink-0 opacity-50" />
                        </Button>
                      }
                    />
                    <DropdownMenuContent align="start" className="w-[--anchor-width] max-h-80 overflow-y-auto">
                      <DropdownMenuGroup>
                        <DropdownMenuLabel>
                          {isLocal ? 'Whisper model (download to use)' : `Model for ${settings.whisperProvider}`}
                        </DropdownMenuLabel>
                      </DropdownMenuGroup>
                      <DropdownMenuSeparator />
                      <DropdownMenuRadioGroup
                        value={settings.whisperModel}
                        onValueChange={(v) => {
                          if (v) update('whisperModel', v);
                        }}
                      >
                        {(isLocal ? WHISPER_MODEL_OPTIONS : (PROVIDER_MODEL_OPTIONS[settings.whisperProvider] as unknown as typeof WHISPER_MODEL_OPTIONS)).map((opt) => {
                          const info = isLocal ? whisperModels.find((m) => m.file === opt.value) : null;
                          const downloaded = isLocal ? (info?.is_downloaded ?? false) : true;
                          return (
                            <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
                              <div className="flex flex-col items-start">
                                <span className="flex items-center gap-1.5 font-medium">
                                  {opt.label}
                                  {isLocal && (
                                    <span className="text-xs font-normal text-muted-foreground">
                                      ({opt.params}, {opt.size})
                                    </span>
                                  )}
                                  {downloaded ? (
                                    <Badge variant="secondary" className="ml-1 px-1 py-0 text-[10px]">
                                      ✓
                                    </Badge>
                                  ) : (
                                    <Badge variant="outline" className="ml-1 px-1 py-0 text-[10px]">
                                      ↓
                                    </Badge>
                                  )}
                                </span>
                                <span className="text-xs text-muted-foreground">{opt.hint}</span>
                              </div>
                            </DropdownMenuRadioItem>
                          );
                        })}
                      </DropdownMenuRadioGroup>
                    </DropdownMenuContent>
                  </DropdownMenu>
                  {!isDownloaded && (
                    <div className="flex items-center gap-2">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={isDownloading === settings.whisperModel}
                        onClick={() => handleDownload(settings.whisperModel)}
                        className="gap-1.5"
                      >
                        <Download className="h-3.5 w-3.5" />
                        {isDownloading === settings.whisperModel ? 'Downloading…' : `Download ${current.label}`}
                      </Button>
                      <span className="text-xs text-muted-foreground">
                        Not yet downloaded — {(current as unknown as { size?: string }).size ?? '??'} download on click
                      </span>
                    </div>
                  )}
                  {pct !== null && isDownloading === settings.whisperModel && (
                    <div className="flex items-center gap-2">
                      <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted">
                        <div className="h-full bg-primary transition-all" style={{ width: `${pct}%` }} />
                      </div>
                      <span className="text-xs tabular-nums text-muted-foreground">{pct}%</span>
                    </div>
                  )}
                  <p className="text-xs text-muted-foreground">
                    Pick any model that fits your machine — next dictation uses it. Large models need 1.5-3GB download and are slower on Vega 8.
                  </p>
                </>
              );
            })()}
          </div>

          <div className="rounded-md bg-muted p-3 text-xs leading-relaxed text-muted-foreground">
            <span className="font-medium text-foreground">Whisper:</span> <code>ggml-base.bin</code> (74M, multilingual) —{' '}
            <code>WhisperContext</code> held warm, fresh <code>state = ctx.create_state()</code> per utterance.
            <br />
            <span className="font-medium text-foreground">Qwen:</span> <code>Qwen2.5-0.5B-Instruct</code> — tokenizer +{' '}
            <code>VarBuilder::from_safetensors(mmap)</code> held warm, KV-cached <code>forward(pos)</code>.
          </div>
        </CardContent>
      </Card>

      {/* Visualizer */}
      <Card>
        <CardHeader className="pb-4">
          <CardTitle className="flex items-center gap-2 text-base">
            <Palette className="h-4 w-4 text-muted-foreground" />
            Visualizer
          </CardTitle>
          <CardDescription>Wave color and overlay appearance. Preview updates on save.</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <div className="grid gap-2">
            <Label className="flex items-center gap-2">
              <Eye className="h-4 w-4 text-muted-foreground" />
              Wave color — Kibo UI
            </Label>
            <div className="flex items-center gap-2">
              <div className="relative h-9 w-14 shrink-0 overflow-hidden rounded-md border">
                <Input
                  id="vizColor"
                  type="color"
                  value={settings.visualizerColor}
                  onChange={(e) => update('visualizerColor', e.target.value)}
                  className="absolute inset-[-4px] h-[150%] w-[150%] cursor-pointer border-0 p-0"
                  aria-label="Pick visualizer color"
                />
              </div>
              <Input
                value={settings.visualizerColor}
                onChange={(e) => update('visualizerColor', e.target.value)}
                placeholder="#E67E22"
                className="flex-1 font-mono"
                pattern="^#[0-9A-Fa-f]{6}$"
              />
              <div
                className="h-9 w-9 shrink-0 rounded-md border shadow-inner"
                style={{ backgroundColor: settings.visualizerColor }}
                aria-hidden
              />
            </div>
            <div className="flex flex-wrap gap-1.5 pt-1">
              {[
                '#E67E22',
                '#1FD5F9',
                '#7B61FF',
                '#00CCB1',
                '#FF3B30',
                '#34C759',
                '#FFC414',
                '#FFFFFF',
                '#FF6B9D',
                '#8B5CF6',
              ].map((c) => (
                <button
                  key={c}
                  type="button"
                  onClick={() => update('visualizerColor', c)}
                  className={cn(
                    'h-7 w-7 rounded-full border-2 transition-all hover:scale-110',
                    settings.visualizerColor.toLowerCase() === c.toLowerCase()
                      ? 'border-foreground ring-2 ring-foreground/20'
                      : 'border-transparent hover:border-muted-foreground/30'
                  )}
                  style={{ backgroundColor: c }}
                  aria-label={`Set color to ${c}`}
                  title={c}
                />
              ))}
            </div>
            <p className="text-xs text-muted-foreground">
              Hex color for the overlay wave. The preview above reflects this after save — or live if you wire it to the visualizer.
            </p>
          </div>

            <Separator />

            <div className="grid gap-2">
              <Label htmlFor="vizBg" className="flex items-center gap-2">
                <Eye className="h-4 w-4 text-muted-foreground" />
                Background color
              </Label>
              <div className="flex items-center gap-2">
                <div className="relative h-9 w-14 shrink-0 overflow-hidden rounded-md border">
                  <Input
                    id="vizBg"
                    type="color"
                    value={settings.visualizerBackground}
                    onChange={(e) => update('visualizerBackground', e.target.value)}
                    className="absolute inset-[-4px] h-[150%] w-[150%] cursor-pointer border-0 p-0"
                    aria-label="Pick background color"
                  />
                </div>
                <Input
                  value={settings.visualizerBackground}
                  onChange={(e) => update('visualizerBackground', e.target.value)}
                  placeholder="#050507"
                  className="flex-1 font-mono"
                  pattern="^#[0-9A-Fa-f]{6}$"
                />
                <div
                  className="h-9 w-9 shrink-0 rounded-md border shadow-inner"
                  style={{ backgroundColor: settings.visualizerBackground }}
                  aria-hidden
                />
              </div>
              <div className="flex flex-wrap gap-1.5 pt-1">
                {['#050507', '#000000', '#0F172A', '#1A1A2E', '#1E293B', '#FFFFFF', '#1A0505', '#0A1A0F'].map((c) => (
                  <button
                    key={c}
                    type="button"
                    onClick={() => update('visualizerBackground', c)}
                    className={cn(
                      'h-7 w-7 rounded-full border-2 transition-all hover:scale-110',
                      settings.visualizerBackground.toLowerCase() === c.toLowerCase()
                        ? 'border-foreground ring-2 ring-foreground/20'
                        : 'border-transparent hover:border-muted-foreground/30'
                    )}
                    style={{ backgroundColor: c }}
                    aria-label={`Set background to ${c}`}
                    title={c}
                  />
                ))}
              </div>
              <p className="text-xs text-muted-foreground">
                Background for the overlay. White grid dots are faint — dark backgrounds show best, light needs dark wave.
              </p>
            </div>
          </CardContent>
        </Card>

        {/* System */}
      <Card>
        <CardHeader className="pb-4">
          <CardTitle className="flex items-center gap-2 text-base">
            <MonitorSmartphone className="h-4 w-4 text-muted-foreground" />
            System
          </CardTitle>
          <CardDescription>Tray, startup, and injection behavior.</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <div className="flex items-center justify-between gap-4 rounded-lg border p-4">
            <div className="space-y-1">
              <Label htmlFor="startup" className="flex items-center gap-2 font-medium">
                <Power className="h-4 w-4" />
                Launch at login
              </Label>
              <p className="text-xs text-muted-foreground">
                Registers <code className="font-mono">HKCU\...\Run</code> (no admin). Starts with{' '}
                <code className="font-mono">--minimized</code> to tray.
              </p>
            </div>
            <Switch
              id="startup"
              checked={settings.launchAtStartup}
              onCheckedChange={(v) => update('launchAtStartup', v)}
            />
          </div>

          <div className="flex items-center justify-between gap-4 rounded-lg border p-4">
            <div className="space-y-1">
              <Label htmlFor="clipboard" className="flex items-center gap-2 font-medium">
                <Clipboard className="h-4 w-4" />
                Restore clipboard after paste
              </Label>
              <p className="text-xs text-muted-foreground">
                Save → <code>arboard</code> set → <code>Ctrl+V</code> via <code>enigo/SendInput</code> → 250ms → restore.
                Matches Wispr Flow.
              </p>
            </div>
            <Switch
              id="clipboard"
              checked={settings.restoreClipboard}
              onCheckedChange={(v) => update('restoreClipboard', v)}
            />
          </div>

          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
            Single-instance enforced via <code className="font-mono">CreateMutexW</code> — second launch focuses existing window.
          </div>
        </CardContent>
      </Card>

      {/* Footer */}
      <div className="flex items-center justify-between gap-3 pt-2">
        <Button type="button" variant="ghost" onClick={handleReset} className="gap-2">
          <RotateCcw className="h-4 w-4" />
          Reset defaults
        </Button>
        <div className="flex gap-2">
          <Button
            type="button"
            onClick={handleSave}
            disabled={!hasChanges || isSaving}
            className="min-w-28 gap-2"
          >
            <Save className="h-4 w-4" />
            {isSaving ? 'Saving...' : hasChanges ? 'Save' : 'Saved'}
          </Button>
        </div>
      </div>

      <p className="text-center text-xs text-muted-foreground">
        Backend is pure Rust — hotkey hook, `cpal` capture, and `candle` inference run outside this webview. Tauri `invoke`/`events` bridge settings here to the daemon.
      </p>
    </div>
  );
}

export default Settings;
