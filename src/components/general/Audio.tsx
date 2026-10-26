"use client"

import { Info, Mic, ChevronDown } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Button } from '@/components/ui/button'
import { TooltipTip } from '@/components/ui/tooltip'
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

function Audio({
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
        <CardDescription>Captures live audio and resamples it to 16kHz mono.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="grid gap-2">
          <div className="flex min-w-0 items-center gap-2">
            <Label htmlFor="mic">Microphone device</Label>
            <TooltipTip label="Works with any mic sample rate. Live audio is never rejected.">
              <Button
                type="button"
                variant="ghost"
                size="icon-xs"
                aria-label="About microphone device"
                className="text-muted-foreground"
              >
                <Info aria-hidden />
              </Button>
            </TooltipTip>
          </div>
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
            <DropdownMenuContent align="start" className="max-h-80 overflow-y-auto">
              <DropdownMenuGroup>
                <DropdownMenuLabel>Microphone device</DropdownMenuLabel>
              </DropdownMenuGroup>
              <DropdownMenuSeparator />
              <DropdownMenuRadioGroup value={micDeviceId} onValueChange={(v) => onMicChange?.(v)}>
                {availableMicDevices.map((d) => (
                  <DropdownMenuRadioItem key={d.id} value={d.id} className="gap-2">
                    <span className="block truncate">{d.label}</span>
                  </DropdownMenuRadioItem>
                ))}
              </DropdownMenuRadioGroup>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </CardContent>
    </Card>
  )
}

export default Audio
