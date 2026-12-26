"use client"

import { useState } from 'react'
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Check, Copy, RefreshCw } from 'lucide-react'
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from '@/components/ui/tooltip'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { formatModelName } from '@/components/model/stt/options'
import { SpeakerTranscript } from '@/components/shared/speaker-transcript'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { copyText, type HistoryEntry } from '@/lib/tauri'
import { AudioPlayer } from '@/components/history/audio-player'
import { cn } from '@/lib/utils'

type HistoryKind = 'all' | 'diarized' | 'plain' | 'failed'

// Optional timestamp keeps pre-timestamp history entries detectable.
const SPEAKER_LINE = /^(?:\[\d{1,2}:\d{2}(?::\d{2})?\]\s+)?Speaker \d+:/m

/** True when the transcript went through the diarization pass (what job
 * was done: transcribed vs diarized). Detected from the `Speaker N:` lines
 * so it also marks entries logged before any schema existed. */
function isDiarized(transcript: string): boolean {
  return SPEAKER_LINE.test(transcript)
}

function matchesKind(entry: HistoryEntry, kind: HistoryKind): boolean {
  if (kind === 'failed') return !entry.ok
  if (kind === 'diarized') return entry.ok && isDiarized(entry.transcript)
  if (kind === 'plain') return entry.ok && !isDiarized(entry.transcript)
  return true
}

function filterEntries(entries: HistoryEntry[], kind: HistoryKind, query: string): HistoryEntry[] {
  const q = query.trim().toLowerCase()
  return entries.filter(
    (entry) =>
      matchesKind(entry, kind) && (!q || entry.transcript.toLowerCase().includes(q))
  )
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

function HistoryFilters({
  query,
  kind,
  onQueryChange,
  onKindChange,
}: {
  query: string
  kind: HistoryKind
  onQueryChange: (query: string) => void
  onKindChange: (kind: HistoryKind) => void
}) {
  return (
    <div className="flex flex-col gap-2 sm:flex-row">
      <Input
        inputMode="search"
        autoComplete="off"
        placeholder="Filter transcripts…"
        value={query}
        aria-label="Filter transcripts by text"
        onChange={(event) => onQueryChange(event.target.value)}
        className="flex-1"
      />
      <div className="flex gap-2">
        <Select value={kind} onValueChange={(value) => onKindChange(value as HistoryKind)}>
          <SelectTrigger size="sm" className="w-fit" aria-label="Filter by kind">
            <SelectValue />
          </SelectTrigger>
          <SelectContent align="start" alignItemWithTrigger={false}>
            <SelectItem value="all">All kinds</SelectItem>
            <SelectItem value="diarized">Diarized</SelectItem>
            <SelectItem value="plain">Plain</SelectItem>
            <SelectItem value="failed">Failed</SelectItem>
          </SelectContent>
        </Select>
      </div>
    </div>
  )
}

function HistoryEntryRow({
  entry,
  copied,
  onCopy,
  onOpen,
}: {
  entry: HistoryEntry
  copied: boolean
  onCopy: (entry: HistoryEntry) => void
  onOpen: (id: number) => void
}) {
  const timestamp = new Date(entry.at_unix_ms).toLocaleString()
  const diarized = entry.ok && isDiarized(entry.transcript)

  return (
    <div className="flex items-start justify-between gap-2 p-3">
      <div className="flex min-w-0 flex-col gap-1.5">
        <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
          <span className="tabular-nums">{timestamp}</span>
          <span className="tabular-nums">{(entry.latency_ms / 1000).toFixed(1)}s</span>
          <span>{entry.provider}</span>
          <Badge variant="outline" className="font-mono text-[10px]">
            {formatModelName(entry.model)}
          </Badge>
          {!entry.ok && (
            <Badge variant="destructive" className="text-[10px]">
              ✗ failed
            </Badge>
          )}
          {diarized && (
            <Badge variant="secondary" className="text-[10px]">
              Diarized
            </Badge>
          )}
        </div>
        <button
          type="button"
          className="line-clamp-2 cursor-pointer text-left text-sm hover:underline"
          aria-label={`Open full transcript from ${timestamp}`}
          onClick={() => onOpen(entry.at_unix_ms)}
        >
          {entry.transcript || '(nothing heard)'}
        </button>
      </div>
      {entry.ok && entry.transcript && (
        <div className="flex shrink-0 items-center gap-1">
          <TooltipProvider>
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Copy transcript"
                    onClick={() => onCopy(entry)}
                  >
                    {copied ? (
                      <Check className="h-3.5 w-3.5" />
                    ) : (
                      <Copy className="h-3.5 w-3.5" />
                    )}
                  </Button>
                }
              />
              <TooltipContent>{copied ? 'Copied!' : 'Copy transcript'}</TooltipContent>
            </Tooltip>
          </TooltipProvider>
        </div>
      )}
    </div>
  )
}

function HistoryEntryList({
  entries,
  visible,
  copiedId,
  onCopy,
  onOpen,
}: {
  entries: HistoryEntry[]
  visible: HistoryEntry[]
  copiedId: number | null
  onCopy: (entry: HistoryEntry) => void
  onOpen: (id: number) => void
}) {
  if (entries.length === 0) {
    return <p className="text-sm text-muted-foreground">No utterances yet. Dictate something.</p>
  }
  if (visible.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">No matches — adjust the filter.</p>
    )
  }
  return (
    // List is capped at ~5 entries; the scrollbar appears only on overflow.
    <ScrollArea viewportClassName="max-h-[340px]">
      <div className="flex flex-col divide-y divide-border rounded-md border">
        {visible.map((entry) => (
          <HistoryEntryRow
            key={entry.at_unix_ms}
            entry={entry}
            copied={copiedId === entry.at_unix_ms}
            onCopy={onCopy}
            onOpen={onOpen}
          />
        ))}
      </div>
    </ScrollArea>
  )
}

function HistoryActions({
  confirmingClear,
  onExport,
  onClear,
}: {
  confirmingClear: boolean
  onExport: () => void
  onClear: () => void
}) {
  return (
    <div className="flex items-center gap-2">
      <Button type="button" variant="outline" size="sm" onClick={onExport}>
        Export JSON
      </Button>
      <Button
        type="button"
        variant={confirmingClear ? 'default' : 'outline'}
        size="sm"
        className={cn(
          confirmingClear &&
            'border-destructive bg-destructive text-destructive-foreground hover:bg-destructive/90 hover:text-destructive-foreground'
        )}
        onClick={onClear}
      >
        {confirmingClear ? 'Confirm clear?' : 'Clear history'}
      </Button>
    </div>
  )
}

function HistoryDetailDialog({
  openEntry,
  copiedId,
  onClose,
  onCopy,
}: {
  openEntry: HistoryEntry | null
  copiedId: number | null
  onClose: () => void
  onCopy: (entry: HistoryEntry) => void
}) {
  const copied = openEntry !== null && copiedId === openEntry.at_unix_ms
  const hasRecording = Boolean(openEntry?.recording_id)

  return (
    <Dialog
      open={openEntry !== null}
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      <DialogContent>
        {openEntry && (
          <>
            <DialogHeader className="shrink-0">
              <DialogTitle className="tabular-nums">
                {new Date(openEntry.at_unix_ms).toLocaleString()}
              </DialogTitle>
              <DialogDescription className="font-mono">
                {openEntry.provider} · {formatModelName(openEntry.model)} ·{' '}
                {(openEntry.audio_secs).toFixed(1)}s · {openEntry.chars} chars
              </DialogDescription>
            </DialogHeader>
            <ScrollArea viewportClassName="max-h-[50vh]">
              <SpeakerTranscript
                transcript={openEntry.transcript}
                className="pr-4 text-sm whitespace-pre-wrap"
              />
            </ScrollArea>
            {openEntry.ok && openEntry.transcript && (
              <DialogFooter
                className={cn(
                  'shrink-0',
                  hasRecording && 'sm:items-center sm:justify-between'
                )}
              >
                {openEntry.recording_id && (
                  <AudioPlayer
                    key={openEntry.at_unix_ms}
                    recordingId={openEntry.recording_id}
                  />
                )}
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="gap-1.5"
                  onClick={() => onCopy(openEntry)}
                >
                  {copied ? (
                    <Check className="h-3.5 w-3.5" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                  {copied ? 'Copied!' : 'Copy transcript'}
                </Button>
              </DialogFooter>
            )}
          </>
        )}
      </DialogContent>
    </Dialog>
  )
}

export function History({
  entries,
  refreshing,
  onRefresh,
  onClear,
}: {
  entries: HistoryEntry[]
  refreshing: boolean
  onRefresh: () => Promise<void>
  onClear: () => Promise<void>
}) {
  const [copiedId, setCopiedId] = useState<number | null>(null)
  const [confirmingClear, setConfirmingClear] = useState(false)
  const [actionError, setActionError] = useState<string | null>(null)
  const [openId, setOpenId] = useState<number | null>(null)
  const openEntry = entries.find((entry) => entry.at_unix_ms === openId) ?? null
  const [query, setQuery] = useState('')
  const [kind, setKind] = useState<HistoryKind>('all')
  const visible = filterEntries(entries, kind, query)
  const hasEntries = entries.length > 0

  const handleCopy = async (entry: HistoryEntry) => {
    setActionError(null)
    try {
      await copyText(entry.transcript)
      setCopiedId(entry.at_unix_ms)
      setTimeout(() => setCopiedId((id) => (id === entry.at_unix_ms ? null : id)), 1500)
    } catch (error) {
      setActionError(errorMessage(error))
    }
  }

  const handleExport = () => {
    const blob = new Blob([JSON.stringify(entries, null, 2)], { type: 'application/json' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = 'dictation-history.json'
    a.click()
    URL.revokeObjectURL(url)
  }

  const handleRefresh = async () => {
    setActionError(null)
    try {
      await onRefresh()
    } catch (error) {
      setActionError(errorMessage(error))
    }
  }

  const handleClear = async () => {
    if (!confirmingClear) {
      setConfirmingClear(true)
      return
    }
    setConfirmingClear(false)
    setActionError(null)
    try {
      await onClear()
    } catch (error) {
      setActionError(errorMessage(error))
    }
  }

  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="text-base">History</CardTitle>
        <CardDescription>Recent utterances, newest first.</CardDescription>
        <CardAction>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={refreshing}
            onClick={() => void handleRefresh()}
          >
            <RefreshCw
              aria-hidden
              data-icon="inline-start"
              className={refreshing ? 'animate-spin motion-reduce:animate-none' : undefined}
            />
            {refreshing ? 'Refreshing…' : 'Refresh'}
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {hasEntries && (
          <HistoryFilters
            query={query}
            kind={kind}
            onQueryChange={setQuery}
            onKindChange={setKind}
          />
        )}
        <HistoryEntryList
          entries={entries}
          visible={visible}
          copiedId={copiedId}
          onCopy={(entry) => void handleCopy(entry)}
          onOpen={setOpenId}
        />
        {hasEntries && visible.length !== entries.length && (
          <p className="text-xs text-muted-foreground tabular-nums">
            Showing {visible.length} of {entries.length}
          </p>
        )}
        {hasEntries && (
          <HistoryActions
            confirmingClear={confirmingClear}
            onExport={handleExport}
            onClear={() => void handleClear()}
          />
        )}
        {actionError && <span className="text-xs text-destructive">{actionError}</span>}
        <p className="text-[11px] text-muted-foreground">
          Stored only on this machine: %APPDATA%\Diarvox\history.json
        </p>
        <HistoryDetailDialog
          openEntry={openEntry}
          copiedId={copiedId}
          onClose={() => setOpenId(null)}
          onCopy={(entry) => void handleCopy(entry)}
        />
      </CardContent>
    </Card>
  )
}
