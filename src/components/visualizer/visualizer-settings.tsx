"use client"

import { Palette } from "lucide-react"
import { InfoTip } from '@/components/shared/info-tip'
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
          <CardDescription>Wave color and overlay appearance.</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-6">
          <div className="grid min-w-0 content-start gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <Label className="flex items-center gap-2">Wave color</Label>
              <InfoTip
                label="Wave color"
                description="Hex color for the overlay wave."
              />
            </div>
            <div className="flex items-center gap-3">
              <ColorSwatchPicker value={visualizerColor} onChange={onChangeVisualizerColor} label="Pick wave color" />
              <Input value={visualizerColor} onChange={(e) => onChangeVisualizerColor(e.target.value)} className="flex-1" />
            </div>
          </div>

          <div className="grid min-w-0 content-start gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <Label className="flex items-center gap-2">Background color</Label>
              <InfoTip
                label="Background color"
                description="Background for the overlay. Dark backgrounds show best; on light ones, use a dark wave."
              />
            </div>
            <div className="flex items-center gap-3">
              <ColorSwatchPicker value={visualizerBackground} onChange={onChangeVisualizerBackground} label="Pick background color" />
              <Input value={visualizerBackground} onChange={(e) => onChangeVisualizerBackground(e.target.value)} className="flex-1" />
            </div>
          </div>

          <div className="grid min-w-0 content-start gap-2">
            <div className="flex items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-2">
                <Label>Border color</Label>
                <InfoTip
                  label="Border color"
                  description="Animated border around the overlay. Four corner glows, or one flat color."
                />
              </div>
              <div className="flex shrink-0 items-center gap-2">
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
          </div>
        </CardContent>
      </Card>
    </div>
  )
}
