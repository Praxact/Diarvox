"use client"

import type { ReactNode } from 'react'
import { Activity, RotateCcw } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import type { HealthModelInfo, HealthSnapshot } from '@/lib/tauri'
import { formatModelName, modelStatusLabel } from '@/components/model/stt/options'
import { providerLabel } from '@/components/model/llm/options'

function ReadinessRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 py-1.5">
      <span className="font-mono text-[11px] font-medium tracking-[0.12em] uppercase text-muted-foreground">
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

function modelTone(
  downloaded: boolean,
  capability?: HealthModelInfo['capability'],
  bundled = false,
  canDelete = false,
): BadgeTone {
  if (!downloaded || capability === 'insufficientMemory') return 'destructive'
  if (capability === 'tight' || (bundled && !canDelete)) return 'outline'
  return 'secondary'
}

function ModelReadiness({ health }: { health: HealthSnapshot }) {
  if (health.provider !== 'local') {
    return (
      <>
        <span className="font-mono text-xs">{formatModelName(health.model)}</span>
        <Badge variant="outline" className="text-xs">
          Cloud model
        </Badge>
      </>
    )
  }

  const info = health.model_info
  const downloaded = info?.is_downloaded ?? health.model_downloaded
  return (
    <span className="flex flex-col items-end gap-1">
      <span className="flex flex-wrap items-center justify-end gap-2">
        <span className="font-mono text-xs">{info?.label ?? formatModelName(health.model)}</span>
        {info && (
          <span className="text-[11px] text-muted-foreground">
            {info.params} · {info.size_mb}MB
          </span>
        )}
        <Badge
          variant={modelTone(downloaded, info?.capability, info?.is_bundled, info?.can_delete)}
          className="text-xs"
        >
          {modelStatusLabel(
            downloaded,
            false,
            info?.capability,
            info?.is_bundled,
            info?.can_delete,
          )}
        </Badge>
      </span>
      {info?.capability_hint && (
        <span className="max-w-64 text-right text-[11px] text-muted-foreground">
          {info.capability_hint}
        </span>
      )}
    </span>
  )
}

function llmCleanupTone(health: HealthSnapshot): BadgeTone {
  if (!health.llm_cleanup_enabled) return 'outline'
  return health.llm_ready ? 'secondary' : 'destructive'
}

function llmCleanupStatus(health: HealthSnapshot): string {
  if (!health.llm_cleanup_enabled) return 'Off'
  if (health.llm_ready) return 'Ready'
  if (!health.llm_model.trim()) return 'No model'
  if (health.llm_provider !== 'local' && !health.llm_key_present) return 'Key missing'
  return 'Needs setup'
}

function LlmCleanupReadiness({ health }: { health: HealthSnapshot }) {
  const provider = providerLabel(health.llm_provider)
  const model = health.llm_model.trim()
  return (
    <span className="flex flex-col items-end gap-1">
      <span className="flex flex-wrap items-center justify-end gap-2">
        <span className="max-w-48 truncate font-mono text-xs" title={model || undefined}>
          {model || '—'}
        </span>
        <span className="text-[11px] text-muted-foreground">{provider}</span>
        <Badge variant={llmCleanupTone(health)} className="text-xs">
          {llmCleanupStatus(health)}
        </Badge>
      </span>
      {health.llm_cleanup_enabled && health.llm_provider !== 'local' && !health.llm_key_present && (
        <span className="max-w-64 text-right text-[11px] text-muted-foreground">
          No API key for {provider}
        </span>
      )}
    </span>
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
      <CardDescription>
        Whether transcription and the configured cleanup stage are ready.
      </CardDescription>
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
  return (
    <div className="divide-y divide-border">
      <ReadinessRow label="Hotkey">
        <span className="font-mono text-xs">
          {health.hotkey} ({health.hotkey_mode})
        </span>
      </ReadinessRow>
      <ReadinessRow label="Microphone">
        <span className="truncate">{health.mic ?? 'System default'}</span>
      </ReadinessRow>
      <ReadinessRow label="STT Model">
        <ModelReadiness health={health} />
      </ReadinessRow>
      <ReadinessRow label="LLM Cleanup">
        <LlmCleanupReadiness health={health} />
      </ReadinessRow>
    </div>
  )
}

function isReady(health: HealthSnapshot | null): boolean {
  if (!health) return false
  const cleanupReady = !health.llm_cleanup_enabled || health.llm_ready
  if (!cleanupReady) return false
  if (health.provider !== 'local') {
    return health.key_present && health.model.trim().length > 0
  }

  const forcedGpuFailed =
    health.gpu_verified === false && health.active_compute?.startsWith('GPU') === true
  return (
    health.cli_present &&
    health.model_downloaded &&
    health.model_info?.capability !== 'insufficientMemory' &&
    !forcedGpuFailed
  )
}

function Readiness({
  health,
  checking,
  onRefresh,
}: {
  health: HealthSnapshot | null
  checking: boolean
  onRefresh: () => void
}) {
  const ready = isReady(health)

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
            Live status needs the app. Open this page in Diarvox, not the browser.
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
