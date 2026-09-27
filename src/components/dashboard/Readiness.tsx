"use client"

import type { ReactNode } from 'react'
import { Activity, RotateCcw } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import type { HealthSnapshot } from '@/lib/tauri'
import { formatModelName } from '@/components/model/stt/options'
import { FEATURES } from '@/config/features'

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

type BadgeTone = 'secondary' | 'destructive' | 'default' | 'outline'

function verdictBadge(ready: boolean): { tone: BadgeTone; text: string } {
  return ready ? { tone: 'secondary', text: 'Ready' } : { tone: 'destructive', text: 'Attention' }
}

function modelBadge(health: HealthSnapshot): { tone: BadgeTone; text: string } {
  if (health.provider !== 'local') return { tone: 'outline', text: 'Cloud model' }
  if (health.model_downloaded) return { tone: 'secondary', text: '✓ Downloaded' }
  return { tone: 'outline', text: '↓ Download needed' }
}

function KeyStatus({ health }: { health: HealthSnapshot }) {
  if (health.provider === 'local') {
    return <span className="text-xs text-muted-foreground">n/a (offline)</span>
  }
  return (
    <Badge variant={health.key_present ? 'secondary' : 'outline'} className="text-xs">
      {health.key_present ? '✓ Saved' : 'Not set'}
    </Badge>
  )
}

function ReadinessHeader({ badge }: { badge?: ReactNode }) {
  return (
    <CardHeader className="pb-4">
      <CardTitle className="flex items-center gap-2 text-base">
        <Activity className="h-4 w-4 text-muted-foreground" />
        Readiness
        {badge}
      </CardTitle>
      <CardDescription>Whether the next hold-to-dictate will work.</CardDescription>
    </CardHeader>
  )
}

function RefreshButton({ checking, onRefresh }: { checking: boolean; onRefresh: () => void }) {
  return (
    <Button type="button" variant="outline" size="sm" onClick={onRefresh} disabled={checking}>
      <RotateCcw className="h-3.5 w-3.5" />
      {checking ? 'Checking…' : 'Refresh'}
    </Button>
  )
}

function ReadinessRows({ health }: { health: HealthSnapshot }) {
  const model = modelBadge(health)
  return (
    <div className="divide-y divide-border">
      <ReadinessRow label="Provider">
        <Badge variant={health.provider === 'local' ? 'secondary' : 'default'} className="text-xs">
          {health.provider === 'local' ? 'Offline' : 'Cloud'} · {health.provider}
        </Badge>
      </ReadinessRow>
      <ReadinessRow label="Model">
        <span className="font-mono text-xs">{formatModelName(health.model)}</span>
        <Badge variant={model.tone} className="text-xs">
          {model.text}
        </Badge>
      </ReadinessRow>
      <ReadinessRow label="Microphone">
        <span className="truncate">{health.mic ?? 'System default'}</span>
      </ReadinessRow>
      {!FEATURES.localOnlyTranscription && (
        <ReadinessRow label="API key">
          <KeyStatus health={health} />
        </ReadinessRow>
      )}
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

  if (checking) {
    return (
      <Card className="w-full">
        <ReadinessHeader />
        <CardContent>
          <p className="text-sm text-muted-foreground">Checking…</p>
          <div className="pt-3">
            <RefreshButton checking onRefresh={onRefresh} />
          </div>
        </CardContent>
      </Card>
    )
  }

  if (!health) {
    return (
      <Card className="w-full">
        <ReadinessHeader />
        <CardContent>
          <p className="text-sm text-muted-foreground">
            Live status needs the app. Open this page in OffRecord, not the browser.
          </p>
        </CardContent>
      </Card>
    )
  }

  const verdict = verdictBadge(ready)
  return (
    <Card className="w-full">
      <ReadinessHeader
        badge={
          <Badge variant={verdict.tone} className="ml-1 text-xs">
            {verdict.text}
          </Badge>
        }
      />
      <CardContent>
        <ReadinessRows health={health} />
        <div className="pt-3">
          <RefreshButton checking={checking} onRefresh={onRefresh} />
        </div>
      </CardContent>
    </Card>
  )
}

export default Readiness
