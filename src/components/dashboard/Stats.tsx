"use client"

import type { HistoryEntry } from '@/lib/tauri'

function isToday(atUnixMs: number): boolean {
  const d = new Date(atUnixMs)
  const now = new Date()
  return (
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate()
  )
}

function isYesterday(atUnixMs: number): boolean {
  const d = new Date(atUnixMs)
  const yesterday = new Date()
  yesterday.setDate(yesterday.getDate() - 1)
  return (
    d.getFullYear() === yesterday.getFullYear() &&
    d.getMonth() === yesterday.getMonth() &&
    d.getDate() === yesterday.getDate()
  )
}

function StatTile({
  label,
  value,
  sub,
  alert,
}: {
  label: string
  value: string
  sub: string
  alert?: boolean
}) {
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-1 rounded-lg border bg-card p-4">
      <span className="font-mono text-[11px] font-medium tracking-[0.12em] uppercase text-muted-foreground">
        {label}
      </span>
      <span className="text-2xl font-semibold tabular-nums tracking-tight">{value}</span>
      <span className={alert ? 'text-xs text-destructive' : 'text-xs text-muted-foreground'}>
        {sub}
      </span>
    </div>
  )
}

function Stats({ entries }: { entries: HistoryEntry[] }) {
  const today = entries.filter((e) => isToday(e.at_unix_ms))
  const yesterdayCount = entries.filter((e) => isYesterday(e.at_unix_ms)).length
  const delta =
    yesterdayCount > 0
      ? `${today.length >= yesterdayCount ? '+' : ''}${Math.round(
          ((today.length - yesterdayCount) / yesterdayCount) * 100,
        )}% vs yesterday`
      : today.length > 0
        ? 'new vs yesterday'
        : 'no utterances yet'
  const avgLatency =
    entries.length > 0
      ? entries.reduce((sum, e) => sum + e.latency_ms, 0) / entries.length
      : 0
  const cloudRows = entries.filter((e) => e.provider !== 'local')
  const cloudMinutes = cloudRows.reduce((sum, e) => sum + e.audio_secs, 0) / 60
  const dayAgo = new Date().getTime() - 24 * 60 * 60 * 1000
  const errors24h = entries.filter((e) => !e.ok && e.at_unix_ms >= dayAgo).length

  return (
    <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
      <StatTile label="Today's utterances" value={String(today.length)} sub={delta} />
      <StatTile
        label="Avg latency"
        value={entries.length > 0 ? `${(avgLatency / 1000).toFixed(1)}s` : '—'}
        sub="per utterance"
      />
      <StatTile
        label="Cloud audio used"
        value={`${cloudMinutes.toFixed(1)} min`}
        sub={`${cloudRows.length} cloud utterances`}
      />
      <StatTile
        label="Errors 24h"
        value={String(errors24h)}
        sub={errors24h > 0 ? 'needs attention' : 'all clear'}
        alert={errors24h > 0}
      />
    </div>
  )
}

export default Stats
