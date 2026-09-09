import Root from '@/layout';
import { AgentAudioVisualizerWave } from '@/components/visualizer/wave/wave-visualizer';
import { FlickeringGrid } from '@/components/visualizer/shared/flickering-grid';
import { BackgroundGradient } from '@/components/visualizer/shared/background-gradient';
import { useEffect, useMemo, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { listen } from '@tauri-apps/api/event';
import { getSettings } from '@/lib/tauri';
import { isLightBackground } from '@/lib/color';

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
  const isLightBg = useMemo(() => isLightBackground(visualizerBackground), [visualizerBackground]);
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
  const [visualizerColor, setVisualizerColor] = useState('#E67E22');
  const [visualizerBackground, setVisualizerBackground] = useState('#050507');
  const [status, setStatus] = useState<DictationStatus>('idle');

  // Load persisted visualizer colors for the overlay (Tauri invoke; browser falls back).
  useEffect(() => {
    getSettings().then((s) => {
      setVisualizerColor(s.visualizerColor);
      setVisualizerBackground(s.visualizerBackground);
    });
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

  // Settings window (label "main" or browser) — delegate to the new sidebar Root
  // which now owns DictationSettings via Tauri and composes General/Audio/System + Model + Visualizer.
  return <Root />
}

export default App;