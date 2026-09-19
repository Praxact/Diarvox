import Root from '@/layout';
import { AgentAudioVisualizerWave } from '@/components/visualizer/wave/wave-visualizer';
import { FlickeringGrid } from '@/components/visualizer/shared/flickering-grid';
import { BackgroundGradient } from '@/components/visualizer/shared/background-gradient';
import { useEffect, useEffectEvent, useMemo, useRef, useState } from 'react';
import { getCurrentWindow, PhysicalPosition } from '@tauri-apps/api/window';
import type { KeyboardEvent as ReactKeyboardEvent } from 'react';
import { listen } from '@tauri-apps/api/event';
import { DEFAULT_SETTINGS, getSettings, saveOverlayPosition, type DictationSettingsPayload, type HotkeyModeOption } from '@/lib/tauri';
import { isLightBackground } from '@/lib/color';
import { DEFAULT_GRADIENT_COLORS, type GradientColors, type GradientMode } from '@/lib/gradient';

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

/** Status text shown under the wave on the overlay. Hint follows the configured hotkey + mode. */
function statusTextFor(status: DictationStatus, hotkey: string, mode: HotkeyModeOption): string {
  switch (status) {
    case 'recording':
      return mode === 'toggle' ? `Listening… press ${hotkey} again to stop` : `Listening… release ${hotkey}`;
    case 'processing':
      return 'Transcribing & cleaning…';
    default:
      return '';
  }
}

/** The visualizer-only Tauri overlay shown while dictation is active. */
function OverlayWindow({
  visualizerColor,
  visualizerBackground,
  status,
  volume,
  hotkey,
  hotkeyMode,
  gradientColors,
  gradientMode,
  gradientSolidColor,
}: {
  visualizerColor: string;
  visualizerBackground: string;
  status: DictationStatus;
  volume: number;
  hotkey: string;
  hotkeyMode: HotkeyModeOption;
  gradientColors: GradientColors;
  gradientMode: GradientMode;
  gradientSolidColor: string;
}) {
  const waveState = waveStateFor(status);
  const positionSaveTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const isLightBg = useMemo(
    () => isLightBackground(visualizerBackground),
    [visualizerBackground],
  );
  const gridColor = isLightBg ? 'rgb(0, 0, 0)' : 'rgb(255, 255, 255)';

  useEffect(() => {
    if (!isTauri()) return;

    const overlay = getCurrentWindow();
    let unlisten: (() => void) | undefined;
    let cancelled = false;

    overlay
      .onMoved(({ payload }) => {
        if (positionSaveTimer.current) clearTimeout(positionSaveTimer.current);
        positionSaveTimer.current = setTimeout(() => {
          void saveOverlayPosition(payload).catch((error: unknown) => {
            console.error('failed to save overlay position', error);
          });
        }, 250);
      })
      .then((listener) => {
        if (cancelled) listener();
        else unlisten = listener;
      });

    return () => {
      cancelled = true;
      if (positionSaveTimer.current) clearTimeout(positionSaveTimer.current);
      unlisten?.();
    };
  }, []);

  return (
    <div
      data-tauri-overlay
      data-tauri-drag-region=""
      tabIndex={0}
      aria-label="Dictation overlay. Use arrow keys to move it."
      onMouseDown={(event) => {
        if (event.button !== 0) return;
        void getCurrentWindow().startDragging().catch((error: unknown) => {
          console.error('failed to start overlay drag', error);
        });
      }}
      onKeyDown={(event: ReactKeyboardEvent) => {
        const step: Record<string, [number, number]> = {
          ArrowLeft: [-10, 0],
          ArrowRight: [10, 0],
          ArrowUp: [0, -10],
          ArrowDown: [0, 10],
        };
        const delta = step[event.key];
        if (!delta) return;
        event.preventDefault();
        void (async () => {
          try {
            const win = getCurrentWindow();
            const pos = await win.outerPosition();
            const factor = await win.scaleFactor();
            await win.setPosition(
              new PhysicalPosition(
                Math.round(pos.x + delta[0] * factor),
                Math.round(pos.y + delta[1] * factor),
              ),
            );
          } catch (error: unknown) {
            console.error('failed to move overlay', error);
          }
        })();
      }}
      className="flex h-svh w-svw cursor-grab items-center justify-center overflow-hidden rounded-2xl bg-transparent active:cursor-grabbing"
    >
      <BackgroundGradient
        containerClassName="h-full w-full rounded-2xl"
        className="relative flex h-full w-full items-center justify-center overflow-hidden rounded-2xl p-0"
        style={{ backgroundColor: visualizerBackground } as React.CSSProperties}
        animate={status !== 'idle'}
        colors={gradientColors}
        mode={gradientMode}
        solidColor={gradientSolidColor}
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
          size="md"
          state={waveState}
          color={visualizerColor as `#${string}`}
          colorShift={0.08}
          lineWidth={2}
          blur={0.7}
          volume={volume}
          className="pointer-events-none relative w-[60%] max-w-md"
        />
        {statusTextFor(status, hotkey, hotkeyMode) && (
          <div className="pointer-events-none absolute bottom-3 left-0 right-0 text-center text-[11px] font-medium tracking-wide text-white/70">
            {statusTextFor(status, hotkey, hotkeyMode)}
          </div>
        )}
      </BackgroundGradient>
    </div>
  );
}

export function App() {
  const [visualizerColor, setVisualizerColor] = useState(DEFAULT_SETTINGS.visualizerColor);
  const [visualizerBackground, setVisualizerBackground] = useState(DEFAULT_SETTINGS.visualizerBackground);
  const [status, setStatus] = useState<DictationStatus>('idle');
  const [volume, setVolume] = useState(0);
  const [hotkey, setHotkey] = useState(DEFAULT_SETTINGS.hotkey);
  const [hotkeyMode, setHotkeyMode] = useState<HotkeyModeOption>(DEFAULT_SETTINGS.hotkeyMode);
  const [gradientColors, setGradientColors] = useState<GradientColors>([...DEFAULT_GRADIENT_COLORS]);
  const [gradientMode, setGradientMode] = useState<GradientMode>(DEFAULT_SETTINGS.gradientMode);
  const [gradientSolidColor, setGradientSolidColor] = useState(DEFAULT_SETTINGS.gradientSolidColor);

  // Applies persisted settings to overlay state (mount + every recording start,
  // so saves apply without an app restart). Effect-event: always fresh, never
  // re-triggers effects that call it.
  const applyOverlaySettings = useEffectEvent((s: DictationSettingsPayload) => {
    setVisualizerColor(s.visualizerColor);
    setVisualizerBackground(s.visualizerBackground);
    if (s.hotkey) setHotkey(s.hotkey);
    if (s.hotkeyMode === 'hold' || s.hotkeyMode === 'toggle') setHotkeyMode(s.hotkeyMode);
    setGradientColors(s.gradientColors);
    if (s.gradientMode === 'solid' || s.gradientMode === 'gradient') setGradientMode(s.gradientMode);
    if (s.gradientSolidColor) setGradientSolidColor(s.gradientSolidColor);
  });

  // Load persisted visualizer colors + hotkey for the overlay (Tauri invoke; browser falls back).
  useEffect(() => {
    let cancelled = false;
    getSettings().then((s) => {
      if (!cancelled) applyOverlaySettings(s);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  // Tauri event bridge — daemon emits dictation:status on hotkey lifecycle.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    if (isTauri()) {
      let cancelled = false;
      listen<DictationStatus>('dictation:status', (e) => {
        if (!cancelled) {
          setStatus(e.payload);
          if (e.payload === 'recording') {
            setVolume(0);
            // Re-read persisted settings so saves apply without an app
            // restart (hotkey rebinds, visualizer colors).
            getSettings().then((s) => {
              if (cancelled) return;
              applyOverlaySettings(s);
            });
          }
        }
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

  // Live mic level — daemon emits dictation:volume ~20Hz while recording.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    if (isTauri()) {
      let cancelled = false;
      listen<number>('dictation:volume', (e) => {
        if (!cancelled) {
          const v = e.payload;
          setVolume(Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0);
        }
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
          volume={volume}
          hotkey={hotkey}
          hotkeyMode={hotkeyMode}
          gradientColors={gradientColors}
          gradientMode={gradientMode}
          gradientSolidColor={gradientSolidColor}
        />
      );
    }
  }

  // Settings window (label "main" or browser) — delegate to the new sidebar Root
  // which now owns DictationSettings via Tauri and composes General/Audio/System + Model + Visualizer.
  return <Root />
}

export default App;
