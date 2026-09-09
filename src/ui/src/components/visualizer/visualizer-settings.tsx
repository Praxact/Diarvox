"use client"

import { Palette } from "lucide-react"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'

const WAVE_PRESETS = ['#E67E22', '#1FD5F9', '#5EEAD4', '#7C3AED', '#FF4D4F', '#2ECC71', '#FADB14', '#FFFFFF', '#FF7AB6', '#9B5CF6']
const BG_PRESETS = ['#050507', '#000000', '#071228', '#0b1220', '#0f1724', '#111827', '#ffffff', '#2b0b0b', '#042018']

export default function VisualizerSettings({
  visualizerColor,
  onChangeVisualizerColor,
  visualizerBackground,
  onChangeVisualizerBackground,
  className,
}: {
  visualizerColor: string
  onChangeVisualizerColor: (v: string) => void
  visualizerBackground: string
  onChangeVisualizerBackground: (v: string) => void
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
        <CardContent className="flex flex-col gap-6">
          <div className="grid gap-2">
            <Label className="flex items-center gap-2">Wave color — Kibo UI</Label>
            <div className="flex items-center gap-3">
              <div className="h-9 w-9 rounded-md" style={{ background: visualizerColor }} />
              <Input value={visualizerColor} onChange={(e) => onChangeVisualizerColor(e.target.value)} className="flex-1" />
              <div className="h-9 w-9 rounded-md" style={{ background: visualizerColor }} />
            </div>
            <div className="flex gap-2">
              {WAVE_PRESETS.map((c) => (
                <button
                  key={c}
                  aria-label={`preset-${c}`}
                  onClick={() => onChangeVisualizerColor(c)}
                  className={"h-8 w-8 rounded-full border"}
                  style={{ background: c }}
                />
              ))}
            </div>
            <p className="text-xs text-muted-foreground">Hex color for the overlay wave. The preview above reflects this after save — or live if you wire it to the visualizer.</p>
          </div>

          <div className="grid gap-2">
            <Label className="flex items-center gap-2">Background color</Label>
            <div className="flex items-center gap-3">
              <div className="h-9 w-9 rounded-md" style={{ background: visualizerBackground }} />
              <Input value={visualizerBackground} onChange={(e) => onChangeVisualizerBackground(e.target.value)} className="flex-1" />
              <div className="h-9 w-9 rounded-md" style={{ background: visualizerBackground }} />
            </div>
            <div className="flex gap-2">
              {BG_PRESETS.map((c) => (
                <button
                  key={c}
                  aria-label={`bg-${c}`}
                  onClick={() => onChangeVisualizerBackground(c)}
                  className={"h-8 w-8 rounded-full border"}
                  style={{ background: c }}
                />
              ))}
            </div>
            <p className="text-xs text-muted-foreground">Background for the overlay. White grid dots are faint — dark backgrounds show best, light needs dark wave.</p>
          </div>
        </CardContent>
      </Card>
    </div>
  )
}
