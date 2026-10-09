import { WaveVisualizer } from '@/components/visualizer/wave/wave-visualizer';
import { FlickeringGrid } from '@/components/visualizer/shared/flickering-grid';
import { BackgroundGradient } from '@/components/visualizer/shared/background-gradient';
import { useEffect, useMemo, useRef } from 'react';
import { getCurrentWindow, PhysicalPosition } from '@tauri-apps/api/window';
import type { KeyboardEvent as ReactKeyboardEvent } from 'react';
import { type VisualizerState } from '@/hooks/use-wave-visualizer';
import { saveOverlayPosition } from '@/lib/tauri';
import { isLightBackground } from '@/lib/color';
import { type GradientColors, type GradientMode } from '@/lib/gradient';

export type DictationStatus = 'idle' | 'recording' | 'processing';

/* eslint-disable react-refresh/only-export-components -- isTauri/DictationStatus are co-located with their sole consumer on purpose; matches wave-visualizer */
/** True when running inside the Tauri shell (vs plain browser dev at localhost). */
// react-doctor-disable-next-line react-doctor/only-export-components -- isTauri/DictationStatus are co-located with their sole consumer on purpose; matches wave-visualizer
export function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/** Wave state the visualizer understands, mapped from daemon status. */
function waveStateFor(status: DictationStatus): VisualizerState {
  switch (status) {
    case 'recording':
      return 'speaking';
    case 'processing':
      return 'thinking';
    default:
      return 'listening';
  }
}

/** The visualizer-only Tauri overlay shown while dictation is active. */
export function OverlayWindow({
  visualizerColor,
  visualizerBackground,
  status,
  volume,
  gradientColors,
  gradientMode,
  gradientSolidColor,
}: {
  visualizerColor: string;
  visualizerBackground: string;
  status: DictationStatus;
  volume: number;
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
    // react-doctor-disable-next-line react-doctor/no-static-element-interactions -- Tauri drag region must be a plain div (buttons cannot host it); arrow-key move + tabIndex + aria-label already provide keyboard access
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
      className="flex h-svh w-svw cursor-grab items-center justify-center overflow-hidden rounded-full bg-transparent active:cursor-grabbing"
    >
      <BackgroundGradient
        pill
        containerClassName="h-full w-full rounded-full"
        className="relative flex h-full w-full items-center justify-center overflow-hidden rounded-full p-0"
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
        <WaveVisualizer
          size="md"
          state={waveState}
          color={visualizerColor as `#${string}`}
          colorShift={0.08}
          lineWidth={2}
          blur={0.7}
          volume={volume}
          className="pointer-events-none relative w-[85%] max-w-md"
        />
      </BackgroundGradient>
    </div>
  );
}

export default OverlayWindow;
