"use client"

// React import removed (new JSX transform)
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/lib/utils'

export function System({
  launchAtLogin = false,
  restoreClipboard = true,
  onLaunchChange,
  onRestoreChange,
  className,
}: {
  launchAtLogin?: boolean
  restoreClipboard?: boolean
  onLaunchChange?: (v: boolean) => void
  onRestoreChange?: (v: boolean) => void
  className?: string
}) {
  return (
    <Card className={cn('w-full', className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">System</CardTitle>
        <CardDescription>Tray, startup, and injection behavior.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="flex items-center justify-between rounded-lg border p-4">
          <div>
            <Label className="mb-1">Launch at login</Label>
            <p className="text-xs text-muted-foreground">Registers HKCU\\...\\Run (no admin). Starts with --minimized to tray.</p>
          </div>
          <Switch checked={launchAtLogin} onCheckedChange={(v) => onLaunchChange?.(Boolean(v))} />
        </div>

        <div className="flex items-center justify-between rounded-lg border p-4">
          <div>
            <Label className="mb-1">Restore clipboard after paste</Label>
            <p className="text-xs text-muted-foreground">Save → arbboard set → Ctrl+V via enigo/SendInput → 250ms → restore. Matches Wispr Flow.</p>
          </div>
          <Switch checked={restoreClipboard} onCheckedChange={(v) => onRestoreChange?.(Boolean(v))} />
        </div>

        <div className="text-sm text-muted-foreground">Single-instance enforced via CreateMutexW — second launch focuses existing window.</div>
      </CardContent>
    </Card>
  )
}

export default System
