"use client"

import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { Keyboard, Globe, ChevronDown } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuLabel, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuSeparator, DropdownMenuTrigger, } from '@/components/ui/dropdown-menu'
import { Badge } from '@/components/ui/badge'
import { cn } from '@/lib/utils'

export type LanguageOption = 'auto' | 'en' | 'es' | 'fr' | 'de' | 'ja' | 'zh' | 'it' | 'pt' | 'ru' | 'ko' | 'hi' | 'ar'

const LANGUAGE_OPTIONS: { value: LanguageOption; label: string; hint: string }[] = [
  { value: 'en', label: 'English', hint: 'en' },
]

function HotkeyCapture({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [isCapturing, setIsCapturing] = useState(false)
  const [draft, setDraft] = useState(value)
  const display = isCapturing ? draft : value
  const containerRef = useRef<HTMLDivElement>(null)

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
        if (!isModifier) {
          onChangeEffect(combo)
          setIsCapturing(false)
        }
      }
    }

    const handleKeyUp = () => {
      // noop: keep listening until a non-modifier key commits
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
          if (next) setDraft(value)
          setIsCapturing(next)
        }}
        className="shrink-0"
      >
        {isCapturing ? 'Stop' : 'Rebind'}
      </Button>
    </div>
  )
}

export function General({ hotkey, onHotkeyChange, language, onLanguageChange }: {
  hotkey: string
  onHotkeyChange: (v: string) => void
  language: LanguageOption
  onLanguageChange: (v: LanguageOption) => void
}) {
  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Keyboard className="h-4 w-4 text-muted-foreground" />
          General
        </CardTitle>
        <CardDescription>Hold behavior and transcription language.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <div className="grid gap-2">
          <Label htmlFor="hotkey" className="flex items-center gap-1.5">
            Global hotkey (press & hold)
            <span className="text-xs font-normal text-muted-foreground">— release to paste at cursor</span>
          </Label>
          <HotkeyCapture value={hotkey} onChange={onHotkeyChange} />
          <p className="text-xs leading-relaxed text-muted-foreground">
            Uses <code className="rounded bg-muted px-1 py-0.5 font-mono text-xs">WH_KEYBOARD_LL</code> low-level hook. Must pump Win32 messages on a dedicated thread — not `RegisterHotKey`.
          </p>
        </div>

        <div className="grid gap-2">
          <Label htmlFor="language" className="flex items-center gap-2">
            <Globe className="h-4 w-4 text-muted-foreground" />
            Language
          </Label>
          {(() => {
            const current = LANGUAGE_OPTIONS.find((o) => o.value === language) ?? LANGUAGE_OPTIONS[0]
            return (
              <DropdownMenu>
                <DropdownMenuTrigger
                  id="language"
                  render={
                    <Button variant="outline" className="w-full justify-between font-normal">
                      <span className="flex items-center gap-2">
                        <span className="font-medium">{current.label}</span>
                        <span className="text-xs text-muted-foreground">({current.hint})</span>
                      </span>
                      <ChevronDown className="h-4 w-4 shrink-0 opacity-50" />
                    </Button>
                  }
                />
                <DropdownMenuContent align="start" className="w-[--anchor-width] max-h-80 overflow-y-auto">
                  <DropdownMenuGroup>
                    <DropdownMenuLabel>Transcription language</DropdownMenuLabel>
                  </DropdownMenuGroup>
                  <DropdownMenuSeparator />
                  <DropdownMenuRadioGroup value={language} onValueChange={(v) => onLanguageChange(v as LanguageOption)}>
                    {LANGUAGE_OPTIONS.map((opt) => (
                      <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
                        <span className="font-medium">{opt.label}</span>
                        <span className="text-xs text-muted-foreground">({opt.hint})</span>
                      </DropdownMenuRadioItem>
                    ))}
                  </DropdownMenuRadioGroup>
                </DropdownMenuContent>
              </DropdownMenu>
            )
          })()}
          <p className="text-xs text-muted-foreground">
            Locked to <code className="font-mono">en</code> for now — passed as <code className="font-mono">language: Some("en")</code> to whisper.
          </p>
        </div>
      </CardContent>
    </Card>
  )
}

export default General
