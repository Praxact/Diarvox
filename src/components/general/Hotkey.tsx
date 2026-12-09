"use client"

import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { Info, Keyboard, TriangleAlert } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Switch } from '@/components/ui/switch'
import { TooltipTip } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'

function InfoButton({ description, label }: { description: string; label: string }) {
  return (
    <TooltipTip label={description}>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        aria-label={label}
        className="text-muted-foreground"
      >
        <Info aria-hidden />
      </Button>
    </TooltipTip>
  )
}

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

function General({ hotkey, onHotkeyChange, hotkeyMode, onHotkeyModeChange, hotkeyError }: {
  hotkey: string
  onHotkeyChange: (v: string) => void
  hotkeyMode: 'hold' | 'toggle'
  onHotkeyModeChange: (v: 'hold' | 'toggle') => void
  hotkeyError?: string | null
}) {
  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Keyboard className="h-4 w-4 text-muted-foreground" />
          Hotkey
        </CardTitle>
        <CardDescription>The key that starts dictation. Language is auto-detected per utterance.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        {hotkeyError && (
          <Alert variant="destructive">
            <TriangleAlert aria-hidden />
            <AlertTitle>Hotkey unavailable</AlertTitle>
            <AlertDescription>
              <p>{hotkeyError}</p>
              <pre className="my-2 overflow-x-auto rounded-md border bg-muted px-3 py-2 font-mono text-xs text-foreground">
                <code>sudo usermod -aG input $USER</code>
              </pre>
              <p>Run that command, then log out and back in.</p>
            </AlertDescription>
          </Alert>
        )}

        <div className="grid gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <Label htmlFor="hotkey" className="flex items-center gap-1.5">
              Global hotkey
              <span className="text-xs font-normal text-muted-foreground">{hotkeyMode === 'toggle' ? '(press to start, press again to paste)' : '(hold to record, release to paste)'}</span>
            </Label>
            <InfoButton
              description="Listens system-wide, even when the app is in the background."
              label="About global hotkey"
            />
          </div>
          <HotkeyCapture value={hotkey} onChange={onHotkeyChange} />
        </div>

        <div className="flex items-center justify-between gap-4 rounded-lg border p-3">
          <div className="flex min-w-0 items-center gap-2">
            <div className="text-sm font-medium">Toggle to record</div>
            <InfoButton
              description="Press once to start, press again to stop. No holding. Stops by itself after 5 minutes."
              label="About toggle to record"
            />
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
