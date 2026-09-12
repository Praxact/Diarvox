"use client"

import type { ReactNode } from 'react'
import { Activity, RotateCcw } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import type { HealthSnapshot } from '@/lib/tauri'

function ReadinessRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 py-1.5">
      <span className="text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
        {label}
      </span>
      <span className="flex items-center gap-2 text-sm">{children}</span>
    </div>
  )
}

export function Readiness({
  health,
  checking,
  onRefresh,
}: {
  health: HealthSnapshot | null
  checking: boolean
  onRefresh: () => void
}) {
  const ready =
    health !== null &&
    health.cli_present &&
    health.model_downloaded &&
    (health.provider === 'local' || health.key_present)

  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Activity className="h-4 w-4 text-muted-foreground" />
          Readiness
          {!checking && (
            <Badge variant={ready ? 'secondary' : 'destructive'} className="ml-1 text-xs">
              {health ? (ready ? 'Ready' : 'Attention') : 'App only'}
            </Badge>
          )}
        </CardTitle>
        <CardDescription>Whether the next hold-to-dictate will work.</CardDescription>
      </CardHeader>
      <CardContent>
        {checking ? (
          <p className="text-sm text-muted-foreground">Checking…</p>
        ) : health ? (
          <div className="divide-y divide-border">
            <ReadinessRow label="Provider">
              <Badge variant={health.provider === 'local' ? 'secondary' : 'default'} className="text-xs">
                {health.provider === 'local' ? 'Offline' : 'Cloud'} · {health.provider}
              </Badge>
            </ReadinessRow>
            <ReadinessRow label="Model">
              <span className="font-mono text-xs">{health.model}</span>
              <Badge variant={health.model_downloaded ? 'secondary' : 'outline'} className="text-xs">
                {health.provider === 'local'
                  ? health.model_downloaded
                    ? '✓ Downloaded'
                    : '↓ Download needed'
                    : 'Cloud model'}
              </Badge>
            </ReadinessRow>
            <ReadinessRow label="Microphone">
              <span className="truncate">{health.mic ?? 'System default'}</span>
            </ReadinessRow>
            <ReadinessRow label="API key">
              {health.provider === 'local' ? (
                <span className="text-xs text-muted-foreground">n/a (offline)</span>
              ) : (
                <Badge variant={health.key_present ? 'secondary' : 'outline'} className="text-xs">
                  {health.key_present ? '✓ Saved' : 'Not set'}
                </Badge>
              )}
            </ReadinessRow>
            <ReadinessRow label="Stt Engine">
              <Badge variant={health.cli_present ? 'secondary' : 'destructive'} className="text-xs">
                {health.cli_present ? '✓ Ready' : '✗ Missing'}
              </Badge>
            </ReadinessRow>
            <ReadinessRow label="Hotkey">
              <span className="font-mono text-xs">
                {health.hotkey} ({health.hotkey_mode})
              </span>
            </ReadinessRow>
          </div>
        ) : (
          <p className="text-sm text-muted-foreground">
            Live status needs the app — open this page in Local Dictation, not the browser.
          </p>
        )}
        <div className="pt-3">
          <Button type="button" variant="outline" size="sm" onClick={onRefresh} disabled={checking}>
            <RotateCcw className="h-3.5 w-3.5" />
            {checking ? 'Checking…' : 'Refresh'}
          </Button>
        </div>
      </CardContent>
    </Card>
  )
}

export default Readiness
