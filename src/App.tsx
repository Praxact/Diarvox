import Root from '@/layout';
import { OverlayWindow, isTauri, type DictationStatus } from '@/components/shared/overlay-window';
import { useEffect, useEffectEvent, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { listen } from '@tauri-apps/api/event';
import { DEFAULT_SETTINGS, getSettings, type DictationSettingsPayload } from '@/lib/tauri';
import { DEFAULT_GRADIENT_COLORS, type GradientColors, type GradientMode } from '@/lib/gradient';

export function App() {
  const [visualizerColor, setVisualizerColor] = useState(DEFAULT_SETTINGS.visualizerColor);
  const [visualizerBackground, setVisualizerBackground] = useState(DEFAULT_SETTINGS.visualizerBackground);
  const [status, setStatus] = useState<DictationStatus>('idle');
  const [volume, setVolume] = useState(0);
  const [gradientColors, setGradientColors] = useState<GradientColors>([...DEFAULT_GRADIENT_COLORS]);
  const [gradientMode, setGradientMode] = useState<GradientMode>(DEFAULT_SETTINGS.gradientMode);
  const [gradientSolidColor, setGradientSolidColor] = useState(DEFAULT_SETTINGS.gradientSolidColor);

  // Applies persisted settings to overlay state (mount + every recording start,
  // so saves apply without an app restart). Effect-event: always fresh, never
  // re-triggers effects that call it.
  const applyOverlaySettings = useEffectEvent((s: DictationSettingsPayload) => {
    setVisualizerColor(s.visualizerColor);
    setVisualizerBackground(s.visualizerBackground);
    setGradientColors(s.gradientColors);
    if (s.gradientMode === 'solid' || s.gradientMode === 'gradient') setGradientMode(s.gradientMode);
    if (s.gradientSolidColor) setGradientSolidColor(s.gradientSolidColor);
  });

  // Load persisted visualizer colors for the overlay (Tauri invoke; browser falls back).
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
            // restart (visualizer colors).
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
