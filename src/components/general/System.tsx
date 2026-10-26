"use client"

// React import removed (new JSX transform)
import { Info } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { Button } from '@/components/ui/button'
import { TooltipTip } from '@/components/ui/tooltip'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { cn } from '@/lib/utils'
import type { CalibrationInfo, ComputeOption } from '@/lib/tauri'

function SectionLabel({
  label,
  description,
  htmlFor,
}: {
  label: string
  description: string
  htmlFor?: string
}) {
  return (
    <div className="flex min-w-0 items-center gap-2">
      <Label htmlFor={htmlFor}>{label}</Label>
      <TooltipTip label={description}>
        <Button
          type="button"
          variant="ghost"
          size="icon-xs"
          aria-label={`About ${label}`}
          className="text-muted-foreground"
        >
          <Info aria-hidden />
        </Button>
      </TooltipTip>
    </div>
  )
}

function System({
  launchAtLogin = false,
  restoreClipboard = true,
  compute = 'auto',
  activeCompute,
  calibration,
  isRecalibrating = false,
  recalibrateNotice,
  onLaunchChange,
  onRestoreChange,
  onComputeChange,
  onRecalibrate,
  className,
}: {
  launchAtLogin?: boolean
  restoreClipboard?: boolean
  compute?: ComputeOption
  /** What the GPU self-test actually cleared, shown as a hint under Auto. */
  activeCompute?: string
  /** Host speed measurement in use, or undefined before the first calibration. */
  calibration?: CalibrationInfo | null
  isRecalibrating?: boolean
  recalibrateNotice?: string
  onLaunchChange?: (v: boolean) => void
  onRestoreChange?: (v: boolean) => void
  onComputeChange?: (v: ComputeOption) => void
  /** Queues a fresh measurement. Takes effect at the next launch. */
  onRecalibrate?: () => void
  className?: string
}) {
  return (
    <Card className={cn('w-full', className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">System</CardTitle>
        <CardDescription>Tray, startup, and pasting.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="flex items-center justify-between gap-3 rounded-lg border p-4">
          <SectionLabel
            label="Launch at login"
            description="Starts with Windows, minimized to the tray. No admin needed."
          />
          <Switch checked={launchAtLogin} onCheckedChange={(v) => onLaunchChange?.(Boolean(v))} />
        </div>

        <div className="flex items-center justify-between gap-3 rounded-lg border p-4">
          <SectionLabel
            label="Restore clipboard after paste"
            description="Your clipboard is put back after pasting."
          />
          <Switch checked={restoreClipboard} onCheckedChange={(v) => onRestoreChange?.(Boolean(v))} />
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border p-4">
          <div className="flex min-w-0 flex-col gap-1">
            <SectionLabel
              label="Transcription device"
              description="Auto runs a self-test at startup and uses the GPU only if it produces a correct transcript. Forcing a device skips that check."
              htmlFor="compute-select"
            />
            {compute === 'auto' && activeCompute && (
              <p className="text-xs text-muted-foreground">Currently using: {activeCompute}</p>
            )}
          </div>
          <Select
            value={compute}
            onValueChange={(v) => onComputeChange?.(v as ComputeOption)}
          >
            <SelectTrigger id="compute-select" size="sm" className="w-40 shrink-0" aria-label="Transcription device">
              <SelectValue />
            </SelectTrigger>
            <SelectContent align="end" alignItemWithTrigger={false}>
              <SelectItem value="auto">Auto</SelectItem>
              <SelectItem value="cpu">CPU</SelectItem>
              <SelectItem value="gpu">GPU</SelectItem>
            </SelectContent>
          </Select>
        </div>

        <div className="rounded-lg border p-4">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
              <SectionLabel
                label="Speed calibration"
                description="OffRecord times a short clip once to size transcription timeouts for this machine. Takes a few seconds on first launch."
              />
              {calibration ? (
                <p className="text-xs text-muted-foreground">
                  {typeof calibration.cost_rate === 'number'
                    ? `Measured ${calibration.cost_rate.toFixed(2)} s per second of audio${
                        typeof calibration.probe_audio_secs === 'number'
                          ? ` on a ${calibration.probe_audio_secs.toFixed(1)}s clip`
                          : ''
                      }.`
                    : 'Measurement received but not readable.'}
                  {calibration.stale && ' Outdated — will re-measure at next launch.'}
                </p>
              ) : (
                <p className="text-xs text-muted-foreground">
                  Not measured yet — using the default estimate.
                </p>
              )}
            </div>
            {calibration && (
              <Button
                variant="outline"
                size="sm"
                className="shrink-0"
                onClick={() => onRecalibrate?.()}
                disabled={isRecalibrating}
              >
                {isRecalibrating ? 'Queued…' : 'Re-measure'}
              </Button>
            )}
          </div>
          {recalibrateNotice && (
            <p className="mt-2 text-xs text-muted-foreground">{recalibrateNotice}</p>
          )}
        </div>
      </CardContent>
    </Card>
  )
}

export default System
