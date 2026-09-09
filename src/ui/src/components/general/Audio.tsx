"use client"

import { Mic, ChevronDown } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { cn } from '@/lib/utils'

export interface MicDevice {
  id: string
  label: string
}

export function Audio({
  availableMicDevices = [],
  micDeviceId,
  onMicChange,
  className,
}: {
  availableMicDevices?: MicDevice[]
  micDeviceId: string
  onMicChange?: (id: string) => void
  className?: string
}) {
  const current = availableMicDevices.find((d) => d.id === micDeviceId) ?? { id: micDeviceId, label: micDeviceId }

  return (
    <Card className={cn('w-full', className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Mic className="h-4 w-4 text-muted-foreground" />
          Audio
        </CardTitle>
        <CardDescription>Live capture via `cpal` (WASAPI). Auto-resampled to 16kHz mono via `rubato`.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="grid gap-2">
          <Label htmlFor="mic">Microphone device</Label>
          <DropdownMenu>
            <DropdownMenuTrigger
              id="mic"
              render={
                <Button variant="outline" className="w-full justify-between font-normal">
                  <span className="truncate">{current?.label ?? micDeviceId}</span>
                  <ChevronDown className="h-4 w-4 shrink-0 opacity-50" />
                </Button>
              }
            />
            <DropdownMenuContent align="start" className="w-[--anchor-width] max-h-80 overflow-y-auto">
              <DropdownMenuGroup>
                <DropdownMenuLabel>Microphone device</DropdownMenuLabel>
              </DropdownMenuGroup>
              <DropdownMenuSeparator />
              <DropdownMenuRadioGroup value={micDeviceId} onValueChange={(v) => onMicChange?.(v)}>
                {availableMicDevices.map((d) => (
                  <DropdownMenuRadioItem key={d.id} value={d.id} className="gap-2">
                    <span className="truncate">{d.label}</span>
                  </DropdownMenuRadioItem>
                ))}
              </DropdownMenuRadioGroup>
            </DropdownMenuContent>
          </DropdownMenu>
          <p className="text-xs text-muted-foreground">
            Native rate (44.1/48kHz) is resampled on key-up — unlike batch `input.wav`, live input is never hard-rejected.
          </p>
        </div>

        <div className="flex items-center gap-2 rounded-lg border border-dashed bg-muted/20 p-3">
          <div className="h-2 w-2 animate-pulse rounded-full bg-emerald-500" />
          <span className="text-xs text-muted-foreground">
            Hold your hotkey anywhere (Notion, VS Code, Chrome) — audio streams to warm Whisper.
          </span>
        </div>
      </CardContent>
    </Card>
  )
}

export default Audio
