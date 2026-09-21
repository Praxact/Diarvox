"use client"

import { useState } from 'react'
import VisualizerSettings from '@/components/visualizer/visualizer-settings'
import { BackgroundGradient } from '@/components/visualizer/shared/background-gradient'
import { FlickeringGrid } from '@/components/visualizer/shared/flickering-grid'
import { AgentAudioVisualizerWave } from '@/components/visualizer/wave/wave-visualizer'
import type { DictationSettings } from '@/lib/tauri'
import { isLightBackground } from '@/lib/color'

export default function VisualizerPage({
  settings,
  onUpdate,
}: {
  settings: DictationSettings
  onUpdate: <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => void
}) {
  const visualizerColor = settings.visualizerColor
  const visualizerBackground = settings.visualizerBackground
  const [status] = useState<'idle' | 'recording' | 'processing'>('idle')

  const isLightBg = isLightBackground(visualizerBackground)

  const gridColor = isLightBg ? 'rgb(0, 0, 0)' : 'rgb(255, 255, 255)'

  return (
    <div className="bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        {/* Preview header for visualizer */}
        <div className="bg-transparent">
          <div className="mx-auto flex max-w-4xl flex-col gap-3 p-0">
            <BackgroundGradient
              pill
              containerClassName="rounded-full"
              className="relative flex h-40 w-full items-center justify-center overflow-hidden rounded-full p-0"
              style={{ backgroundColor: visualizerBackground } as React.CSSProperties}
              animate={true}
              colors={settings.gradientColors}
              mode={settings.gradientMode}
              solidColor={settings.gradientSolidColor}
            >
              <FlickeringGrid
                className="absolute inset-0"
                squareSize={6}
                gridGap={8}
                color={gridColor}
                maxOpacity={isLightBg ? 0.06 : 0.08}
                flickerChance={0.05}
              />
              <AgentAudioVisualizerWave
                size="xl"
                state={status === 'recording' ? 'speaking' : status === 'processing' ? 'thinking' : 'listening'}
                color={visualizerColor as `#${string}`}
                colorShift={0.08}
                lineWidth={2}
                blur={0.7}
                className="w-[85%] relative"
              />
            </BackgroundGradient>
          </div>
        </div>

        <VisualizerSettings
          visualizerColor={visualizerColor}
          onChangeVisualizerColor={(v) => onUpdate('visualizerColor', v)}
          visualizerBackground={visualizerBackground}
          onChangeVisualizerBackground={(v) => onUpdate('visualizerBackground', v)}
          gradientColors={settings.gradientColors}
          onChangeGradientColors={(v) => onUpdate('gradientColors', v)}
          gradientMode={settings.gradientMode}
          onChangeGradientMode={(v) => onUpdate('gradientMode', v)}
          gradientSolidColor={settings.gradientSolidColor}
          onChangeGradientSolidColor={(v) => onUpdate('gradientSolidColor', v)}
        />
      </div>
    </div>
  )
}
