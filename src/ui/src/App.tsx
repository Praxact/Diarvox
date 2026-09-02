import { Settings } from '@/components/settings/settings';
import { AgentAudioVisualizerWave } from '@/components/visualizer/wave-visualizer';
import { FlickeringGrid } from '@/components/visualizer/flickering-grid';
import { BackgroundGradient } from '@/components/visualizer/background-gradient';
import { useTheme } from '@/components/shared/theme-provider';
import { useEffect, useMemo, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { listen } from '@tauri-apps/api/event';
import { getDevices, getSettings, saveSettings } from '@/lib/tauri';

type DictationStatus = 'idle' | 'recording' | 'processing';

/** True when running inside the Tauri shell (vs plain browser dev at localhost). */
function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/** Wave state the LiveKit visualizer understands, mapped from daemon status. */
function waveStateFor(status: DictationStatus): 'speaking' | 'thinking' | 'listening' {
  switch (status) {
    case 'recording':
      return 'speaking';
    case 'processing':
      return 'thinking';
    default:
      return 'listening';
  }
}

/** Status text shown under the wave on the overlay. */
function statusTextFor(status: DictationStatus): string {
  switch (status) {
    case 'recording':
      return 'Listening… release Ctrl+Alt';
    case 'processing':
      return 'Transcribing & cleaning…';
    default:
      return '';
  }
}

/**
 * The Tauri "overlay" window: transparent, borderless, always-on-top pill
 * with the flickering grid + orange wave. Shown by the Rust daemon on
 * Ctrl+Win press, hidden after the paste. Listens to `dictation:status`.
 */
function OverlayWindow({
  visualizerColor,
  visualizerBackground,
  status,
}: {
  visualizerColor: string;
  visualizerBackground: string;
  status: DictationStatus;
}) {
  const isLightBg = useMemo(() => {
    const hex = visualizerBackground.replace('#', '');
    if (hex.length !== 6) return false;
    const r = parseInt(hex.slice(0, 2), 16);
    const g = parseInt(hex.slice(2, 4), 16);
    const b = parseInt(hex.slice(4, 6), 16);
    return (0.299 * r + 0.587 * g + 0.114 * b) / 255 > 0.6;
  }, [visualizerBackground]);
  const gridColor = isLightBg ? 'rgb(0, 0, 0)' : 'rgb(255, 255, 255)';
  const waveState = waveStateFor(status);

  return (
    <div className="flex h-svh w-svw items-center justify-center overflow-hidden bg-transparent">
      <div className="relative h-[calc(100%-24px)] w-[calc(100%-24px)] overflow-hidden rounded-2xl">
        <BackgroundGradient
          containerClassName="rounded-2xl"
          className="relative flex h-full w-full items-center justify-center overflow-hidden rounded-2xl p-0"
          style={{ backgroundColor: visualizerBackground } as React.CSSProperties}
          animate={status !== 'idle'}
        >
          <FlickeringGrid
            className="absolute inset-0"
            squareSize={4}
            gridGap={6}
            color={gridColor}
            maxOpacity={isLightBg ? 0.06 : 0.08}
            flickerChance={status === 'recording' ? 0.08 : 0.03}
          />
          <AgentAudioVisualizerWave
            size="lg"
            state={waveState}
            color={visualizerColor as `#${string}`}
            colorShift={0.08}
            lineWidth={2}
            blur={0.7}
            className="w-[80%] max-w-xl relative"
          />
          {statusTextFor(status) && (
            <div className="pointer-events-none absolute bottom-3 left-0 right-0 text-center text-[11px] font-medium tracking-wide text-white/70">
              {statusTextFor(status)}
            </div>
          )}
        </BackgroundGradient>
      </div>
    </div>
  );
}

export function App() {
  const { theme, setTheme } = useTheme();
  const [visualizerColor, setVisualizerColor] = useState('#E67E22');
  const [visualizerBackground, setVisualizerBackground] = useState('#050507');
  const [micDevices, setMicDevices] = useState<{ id: string; label: string }[]>([]);
  const [status, setStatus] = useState<DictationStatus>('idle');

  // Load persisted settings + cpal devices once (Tauri invoke; browser falls back).
  useEffect(() => {
    getSettings().then((s) => {
      setVisualizerColor(s.visualizerColor);
      setVisualizerBackground(s.visualizerBackground);
    });
    getDevices().then((names) =>
      setMicDevices(names.map((n) => ({ id: n, label: n }))),
    );
  }, []);

  // Tauri event bridge — daemon emits dictation:status on hotkey lifecycle.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    if (isTauri()) {
      let cancelled = false;
      listen<DictationStatus>('dictation:status', (e) => {
        if (!cancelled) setStatus(e.payload);
      }).then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      });
      return () => {
        cancelled = true;
        unlisten?.();
      };
    }
    return;
  }, []);

  // Overlay window (label "overlay" from tauri.conf.json) renders only the wave.
  if (isTauri()) {
    const label = getCurrentWindow().label;
    if (label === 'overlay') {
      return (
        <OverlayWindow
          visualizerColor={visualizerColor}
          visualizerBackground={visualizerBackground}
          status={status}
        />
      );
    }
  }

  // Plain browser / settings window: preview + full settings UI.
  const isLightBg = (() => {
    const hex = visualizerBackground.replace('#', '');
    if (hex.length !== 6) return false;
    const r = parseInt(hex.slice(0, 2), 16);
    const g = parseInt(hex.slice(2, 4), 16);
    const b = parseInt(hex.slice(4, 6), 16);
    return (0.299 * r + 0.587 * g + 0.114 * b) / 255 > 0.6;
  })();
  const gridColor = isLightBg ? 'rgb(0, 0, 0)' : 'rgb(255, 255, 255)';

  return (
    <div className="min-h-svh bg-background">
      {/* Header preview for overlay - shows visualizer live */}
      <div className="border-b bg-muted/20">
        <div className="mx-auto flex max-w-3xl flex-col gap-3 p-6 pb-4">
          <div className="flex items-center justify-between">
            <div>
              <h2 className="text-sm font-semibold tracking-tight">Overlay Preview (Tauri transparent window)</h2>
              <p className="text-xs text-muted-foreground">Hold Ctrl+Alt anywhere — this wave + status appears</p>
            </div>
            <div className="flex items-center gap-2">
              <span className="rounded-full bg-emerald-500/15 px-2.5 py-1 text-xs font-medium text-emerald-600">live preview</span>
              <button
                type="button"
                onClick={() => setTheme(theme === 'dark' ? 'light' : 'dark')}
                className="rounded-md border bg-background px-2 py-1 text-xs"
                aria-label="Toggle theme"
              >
                {theme}
              </button>
            </div>
          </div>
          <BackgroundGradient
            containerClassName="rounded-xl"
            className="relative flex h-28 w-full items-center justify-center overflow-hidden rounded-xl p-0"
            style={{ backgroundColor: visualizerBackground } as React.CSSProperties}
            animate={true}
          >
            <FlickeringGrid
              className="absolute inset-0"
              squareSize={4}
              gridGap={6}
              color={gridColor}
              maxOpacity={isLightBg ? 0.06 : 0.08}
              flickerChance={0.05}
            />
            <AgentAudioVisualizerWave
              size="lg"
              state="speaking"
              color={visualizerColor as `#${string}`}
              colorShift={0.08}
              lineWidth={2}
              blur={0.7}
              className="w-full max-w-xl relative"
            />
          </BackgroundGradient>
          <p className="text-center text-xs text-muted-foreground">Speaking → amplitude/frequency driven by mic volume (state: speaking/listening/thinking)</p>
        </div>
      </div>

      {/* Settings - main UI, works on localhost:5173 and in Tauri */}
      <Settings
        status={status}
        availableMicDevices={micDevices}
        initialSettings={{ visualizerColor, visualizerBackground }}
        onSave={async (s) => {
          setVisualizerColor(s.visualizerColor);
          setVisualizerBackground(s.visualizerBackground);
          await saveSettings({
            hotkey: s.hotkey,
            language: s.language,
            micDeviceId: s.micDeviceId === 'default' ? null : s.micDeviceId,
            dtype: s.dtype,
            launchAtStartup: s.launchAtStartup,
            restoreClipboard: s.restoreClipboard,
            maxTokens: s.maxTokens,
            visualizerColor: s.visualizerColor,
            visualizerBackground: s.visualizerBackground,
            initialPrompt: s.initialPrompt,
            whisperModel: s.whisperModel,
            whisperProvider: s.whisperProvider,
          });
        }}
        onHotkeyChange={(hk) => console.log('hotkey will be saved on Save:', hk)}
      />
    </div>
  );
}

export default App;