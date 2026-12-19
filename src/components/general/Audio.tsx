"use client"

import { Info, Mic, ChevronDown, RefreshCw } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Button } from '@/components/ui/button'
import { Switch } from '@/components/ui/switch'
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
import { SYSTEM_DEFAULT_MIC_ID, SYSTEM_DEFAULT_MIC_LABEL, type MicDevice } from '@/hooks/use-mic-devices'

function Audio({
  availableMicDevices = [],
  micDeviceId,
  onMicChange,
  isRefreshingMicDevices,
  onRefreshMicDevices,
  echoCancellation = true,
  onEchoCancellationChange,
  className,
}: {
  availableMicDevices?: MicDevice[]
  micDeviceId: string
  onMicChange?: (id: string) => void
  isRefreshingMicDevices?: boolean
  onRefreshMicDevices?: () => void
  echoCancellation?: boolean
  onEchoCancellationChange?: (v: boolean) => void
  className?: string
}) {
  const isDefaultSelection = micDeviceId === SYSTEM_DEFAULT_MIC_ID
  const selectedDevice = availableMicDevices.find((d) => d.id === micDeviceId)
  const isSelectedUnavailable = !isDefaultSelection && !selectedDevice
  const selectedLabel =
    selectedDevice?.label ??
    (isSelectedUnavailable ? `${micDeviceId} (unavailable)` : SYSTEM_DEFAULT_MIC_LABEL)
  const micDescriptionIds = isSelectedUnavailable
    ? 'mic-input-description mic-device-unavailable'
    : 'mic-input-description'

  return (
    <Card className={cn('w-full', className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Mic className="h-4 w-4 text-muted-foreground" />
          Microphone input
        </CardTitle>
        <CardDescription id="mic-input-description">
          Records from the selected microphone. Speakers and headphones are output devices and are not listed here.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="grid gap-2">
          <div className="flex min-w-0 items-center gap-2">
            <Label htmlFor="mic">Input device (microphone)</Label>
            <TooltipTip label="Only recording devices appear here. Works with any mic sample rate. Live audio is never rejected.">
              <Button
                type="button"
                variant="ghost"
                size="icon-xs"
                aria-label="About input device"
                className="text-muted-foreground"
              >
                <Info aria-hidden />
              </Button>
            </TooltipTip>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label="Refresh microphone list"
              title="Refresh microphone list"
              disabled={isRefreshingMicDevices}
              onClick={() => onRefreshMicDevices?.()}
              className="text-muted-foreground"
            >
              <RefreshCw
                aria-hidden
                className={isRefreshingMicDevices ? 'animate-spin motion-reduce:animate-none' : undefined}
              />
            </Button>
          </div>
          <DropdownMenu>
            <DropdownMenuTrigger
              id="mic"
              aria-describedby={micDescriptionIds}
              render={
                <Button variant="outline" className="w-full justify-between font-normal">
                  <span className="truncate">{selectedLabel}</span>
                  <ChevronDown className="h-4 w-4 shrink-0 opacity-50" />
                </Button>
              }
            />
            <DropdownMenuContent align="start" className="max-h-80 overflow-y-auto">
              <DropdownMenuGroup>
                <DropdownMenuLabel>Recording devices (input)</DropdownMenuLabel>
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
          {isSelectedUnavailable && (
            <p
              id="mic-device-unavailable"
              role="status"
              aria-live="polite"
              className="text-xs text-amber-700 dark:text-amber-300"
            >
              Saved microphone is unavailable. Diarvox will use the system default until it reconnects.
            </p>
          )}
        </div>

        <div className="flex flex-wrap items-start justify-between gap-3 rounded-lg border p-4">
          <div className="flex min-w-0 flex-col gap-1">
            <div className="flex min-w-0 items-center gap-2">
              <Label htmlFor="echo-cancellation">Echo cancellation</Label>
              <TooltipTip label="Reduces audio playing through your speakers from being picked up by the microphone during dictation.">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-xs"
                  aria-label="About echo cancellation"
                  className="text-muted-foreground"
                >
                  <Info aria-hidden />
                </Button>
              </TooltipTip>
            </div>
            <p id="echo-cancellation-description" className="text-xs text-muted-foreground">
              Reduces speaker echo while you dictate. Use headphones for the best result; software cannot remove every trace of speaker audio.
            </p>
          </div>
          <Switch
            id="echo-cancellation"
            aria-describedby="echo-cancellation-description"
            checked={echoCancellation}
            onCheckedChange={(v) => onEchoCancellationChange?.(Boolean(v))}
          />
        </div>
      </CardContent>
    </Card>
  )
}

export default Audio
