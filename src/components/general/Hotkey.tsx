"use client"

import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { Keyboard } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/lib/utils'

function HotkeyCapture({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [isCapturing, setIsCapturing] = useState(false)
  const [draft, setDraft] = useState(value)
  const display = isCapturing ? draft : value
  const containerRef = useRef<HTMLDivElement>(null)
  // Mirrors draft for the keyup handler (the effect closure would go stale).
  const draftRef = useRef(value)

  const onChangeEffect = useEffectEvent(onChange)

  useEffect(() => {
    if (!isCapturing) return

    const handleKeyDown = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()

      const parts: string[] = []
      if (e.ctrlKey) parts.push('Ctrl')
      if (e.metaKey) parts.push('Win')
      if (e.altKey) parts.push('Alt')
      if (e.shiftKey) parts.push('Shift')

      const key = e.key
      const isModifier = ['Control', 'Meta', 'Alt', 'Shift', 'OS'].includes(key)
      if (!isModifier) {
        const normalized = key.length === 1 ? key.toUpperCase() : key
        parts.push(normalized)
      }

      if (parts.length > 0) {
        const combo = parts.join('+')
        setDraft(combo)
        draftRef.current = combo
        if (!isModifier) {
          onChangeEffect(combo)
          setIsCapturing(false)
        }
      }
    }

    const handleKeyUp = (e: KeyboardEvent) => {
      // Pure-modifier combos (Ctrl+Win) never see a non-modifier keydown,
      // so commit the draft once every key is released instead.
      if (!e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && draftRef.current) {
        onChangeEffect(draftRef.current)
        setIsCapturing(false)
      }
    }

    window.addEventListener('keydown', handleKeyDown, true)
    window.addEventListener('keyup', handleKeyUp, true)
    return () => {
      window.removeEventListener('keydown', handleKeyDown, true)
      window.removeEventListener('keyup', handleKeyUp, true)
    }
  }, [isCapturing])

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
          <Badge variant="default" className="ml-2 shrink-0 animate-pulse">Listening...</Badge>
        ) : (
          <Keyboard className="h-4 w-4 shrink-0 text-muted-foreground" />
        )}
      </div>
      <Button
        type="button"
        variant={isCapturing ? 'destructive' : 'outline'}
        size="sm"
        onClick={() => {
          const next = !isCapturing
          if (next) {
            setDraft(value)
            draftRef.current = value
          }
          setIsCapturing(next)
        }}
        className="shrink-0"
      >
        {isCapturing ? 'Stop' : 'Rebind'}
      </Button>
    </div>
  )
}

export function General({ hotkey, onHotkeyChange, hotkeyMode, onHotkeyModeChange }: {
  hotkey: string
  onHotkeyChange: (v: string) => void
  hotkeyMode: 'hold' | 'toggle'
  onHotkeyModeChange: (v: 'hold' | 'toggle') => void
}) {
  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Keyboard className="h-4 w-4 text-muted-foreground" />
          Hotkey
        </CardTitle>
        <CardDescription>Hold behavior. Transcription language is auto-detected per utterance.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <div className="grid gap-2">
          <Label htmlFor="hotkey" className="flex items-center gap-1.5">
            Global hotkey {hotkeyMode === 'toggle' ? '(press to start/stop)' : '(press & hold)'}
            <span className="text-xs font-normal text-muted-foreground">— {hotkeyMode === 'toggle' ? 'press again to paste at cursor' : 'release to paste at cursor'}</span>
          </Label>
          <HotkeyCapture value={hotkey} onChange={onHotkeyChange} />
          <p className="text-xs leading-relaxed text-muted-foreground">
            Uses <code className="rounded bg-muted px-1 py-0.5 font-mono text-xs">WH_KEYBOARD_LL</code> low-level hook. Must pump Win32 messages on a dedicated thread — not `RegisterHotKey`.
          </p>
        </div>

        <div className="flex items-center justify-between gap-4 rounded-lg border p-3">
          <div className="space-y-1">
            <div className="text-sm font-medium">Toggle to record</div>
            <p className="text-xs text-muted-foreground">
              Press once to start, press again to stop — no holding. Stops automatically after 5 minutes.
            </p>
          </div>
          <Switch
            checked={hotkeyMode === 'toggle'}
            onCheckedChange={(v) => onHotkeyModeChange(v ? 'toggle' : 'hold')}
            aria-label="Toggle press-to-record"
          />
        </div>
      </CardContent>
    </Card>
  )
}

export default General
