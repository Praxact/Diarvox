"use client"

import { Palette } from "lucide-react"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Input } from '@/components/ui/input'
import { ColorSwatchPicker } from './shared/color-swatch-picker'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/lib/utils'

const GRADIENT_CORNERS = ['Bottom left', 'Top right', 'Bottom right', 'Top left']

export default function VisualizerSettings({
  visualizerColor,
  onChangeVisualizerColor,
  visualizerBackground,
  onChangeVisualizerBackground,
  gradientColors,
  onChangeGradientColors,
  gradientMode,
  onChangeGradientMode,
  gradientSolidColor,
  onChangeGradientSolidColor,
  className,
}: {
  visualizerColor: string
  onChangeVisualizerColor: (v: string) => void
  visualizerBackground: string
  onChangeVisualizerBackground: (v: string) => void
  gradientColors: [string, string, string, string]
  onChangeGradientColors: (v: [string, string, string, string]) => void
  gradientMode: 'solid' | 'gradient'
  onChangeGradientMode: (v: 'solid' | 'gradient') => void
  gradientSolidColor: string
  onChangeGradientSolidColor: (v: string) => void
  className?: string
}) {

  return (
    <div className={cn(className)}>
      <Card>
        <CardHeader className="pb-4">
          <CardTitle className="flex items-center gap-2 text-base">
            <Palette className="h-4 w-4 text-muted-foreground" />
            Visualizer
          </CardTitle>
          <CardDescription>Wave color and overlay appearance. Preview updates on save.</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-6 md:flex-row">
          <div className="grid min-w-0 flex-1 content-start gap-2">
            <Label className="flex items-center gap-2">Wave color</Label>
            <div className="flex items-center gap-3">
              <ColorSwatchPicker value={visualizerColor} onChange={onChangeVisualizerColor} label="Pick wave color" />
              <Input value={visualizerColor} onChange={(e) => onChangeVisualizerColor(e.target.value)} className="flex-1" />
            </div>
            <p className="text-xs text-muted-foreground">Hex color for the overlay wave. The preview above reflects this after save — or live if you wire it to the visualizer.</p>
          </div>

          <div className="grid min-w-0 flex-1 content-start gap-2">
            <Label className="flex items-center gap-2">Background color</Label>
            <div className="flex items-center gap-3">
              <ColorSwatchPicker value={visualizerBackground} onChange={onChangeVisualizerBackground} label="Pick background color" />
              <Input value={visualizerBackground} onChange={(e) => onChangeVisualizerBackground(e.target.value)} className="flex-1" />
            </div>
            <p className="text-xs text-muted-foreground">Background for the overlay. White grid dots are faint — dark backgrounds show best, light needs dark wave.</p>
          </div>

          <div className="grid min-w-0 flex-1 content-start gap-2">
            <div className="flex items-center justify-between gap-2">
              <Label>Border color</Label>
              <div className="flex items-center gap-2">
                <span className="text-xs text-muted-foreground">
                  {gradientMode === 'solid' ? 'Solid border color' : 'Gradient border colors'}
                </span>
                <Switch
                  checked={gradientMode === 'gradient'}
                  onCheckedChange={(v) => onChangeGradientMode(v ? 'gradient' : 'solid')}
                  aria-label={gradientMode === 'solid' ? 'Switch to gradient border' : 'Switch to solid border'}
                />
              </div>
            </div>
            {gradientMode === 'solid' ? (
              <div className="flex items-center gap-3">
                <ColorSwatchPicker value={gradientSolidColor} onChange={onChangeGradientSolidColor} label="Pick frame color" />
                <Input value={gradientSolidColor} onChange={(e) => onChangeGradientSolidColor(e.target.value)} className="flex-1" />
              </div>
            ) : (
              <div className="flex items-start gap-2">
                {gradientColors.map((c, i) => (
                  <div key={GRADIENT_CORNERS[i]} className="flex min-w-0 flex-1 flex-col items-center gap-1">
                    <ColorSwatchPicker
                      value={c}
                      onChange={(hex) => {
                        const next = [...gradientColors] as [string, string, string, string]
                        next[i] = hex
                        onChangeGradientColors(next)
                      }}
                      label={`Pick gradient ${GRADIENT_CORNERS[i]} glow`}
                    />
                    <span className="text-[10px] text-muted-foreground">{GRADIENT_CORNERS[i]}</span>
                    <Input
                      value={c}
                      onChange={(e) => {
                        const next = [...gradientColors] as [string, string, string, string]
                        next[i] = e.target.value
                        onChangeGradientColors(next)
                      }}
                      className="w-full font-mono text-xs"
                      aria-label={`${GRADIENT_CORNERS[i]} hex color`}
                    />
                  </div>
                ))}
              </div>
            )}
            <p className="text-xs text-muted-foreground">Animated border around the overlay — four corner glows, or one flat color.</p>
          </div>
        </CardContent>
      </Card>
    </div>
  )
}
