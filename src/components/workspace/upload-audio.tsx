"use client"

import { useEffect, useState } from 'react'
import { Check, Copy, FileAudio, FolderOpen, RotateCcw, Trash2, Upload, X } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Dropzone } from '@/components/ui/dropzone'
import { Progress } from '@/components/ui/progress'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Separator } from '@/components/ui/separator'
import { Switch } from '@/components/ui/switch'
import { SpeakerTranscript } from '@/components/shared/speaker-transcript'
import { TooltipTip } from '@/components/ui/tooltip'
import { copyText, diarizationModelStatus, isTauri } from '@/lib/tauri'
import { useTauriSubscription } from '@/hooks/use-tauri-subscription'
import { cn } from '@/lib/utils'
import {
  AUDIO_EXTENSIONS,
  MAX_FILE_LABEL,
  ensureProgressDispatcher,
  useFileQueue,
  type QueueItem,
} from './queue-store'

function FileQueueStatus({ item }: { item: QueueItem }) {
  return (
    <span className="shrink-0 text-xs text-muted-foreground tabular-nums">
      {item.status === 'queued' && 'Queued'}
      {item.status === 'transcribing' &&
        (item.labeling
          ? 'Labeling speakers…'
          : item.chunks > 0
            ? `Chunk ${item.chunk} of ${item.chunks}`
            : 'Starting…')}
      {item.status === 'done' &&
        item.result &&
        `${item.result.audio_secs.toFixed(1)}s · ${item.result.chars} chars`}
      {item.status === 'error' && 'Failed'}
    </span>
  )
}

function FileQueueActions({
  item,
  copiedId,
  activeId,
  busy,
  onCopy,
  onRemove,
  onRetry,
  onRetryLabels,
}: {
  item: QueueItem
  copiedId: string | null
  activeId: string | null
  busy: boolean
  onCopy: (item: QueueItem) => void
  onRemove: (id: string) => void
  onRetry: (id: string) => void
  onRetryLabels: (id: string) => void
}) {
  return (
    <>
      {item.status === 'done' && item.result && (
        <Button
          variant="ghost"
          size="icon-sm"
          className="shrink-0"
          aria-label={`Copy transcript for ${item.name}`}
          onClick={() => void onCopy(item)}
        >
          {copiedId === item.id ? <Check /> : <Copy />}
        </Button>
      )}
      {item.status === 'error' && !item.result && (
        <Button
          variant="outline"
          size="sm"
          className="shrink-0 gap-1"
          aria-label={`Retry ${item.name}`}
          onClick={() => void onRetry(item.id)}
          disabled={busy}
        >
          <RotateCcw />
          Retry
        </Button>
      )}
      {item.status === 'done' && item.result?.label_error && (
        <Button
          variant="outline"
          size="sm"
          className="shrink-0 gap-1"
          aria-label={`Retry speaker labels for ${item.name}`}
          onClick={() => void onRetryLabels(item.id)}
          disabled={busy}
        >
          <RotateCcw />
          Retry labels
        </Button>
      )}
      <Button
        variant="ghost"
        size="icon-sm"
        className="shrink-0"
        aria-label={`Remove ${item.name}`}
        onClick={() => onRemove(item.id)}
        disabled={item.id === activeId}
      >
        <X />
      </Button>
    </>
  )
}

function FileQueueBody({ item }: { item: QueueItem }) {
  return (
    <>
      {item.status === 'transcribing' && !item.labeling && (
        <Progress
          value={item.chunks > 0 ? Math.round((item.chunk / item.chunks) * 100) : 0}
          aria-label={`Transcription progress for ${item.name}`}
        />
      )}
      {item.status === 'transcribing' && item.labeling && (
        <p className="text-xs text-muted-foreground">Labeling speakers…</p>
      )}
      {item.status === 'done' && item.result && (
        <ScrollArea viewportClassName="max-h-48">
          <SpeakerTranscript
            transcript={
              item.result.transcript.length > 0 ? item.result.transcript : 'No speech detected.'
            }
            className="pr-4 text-sm whitespace-pre-wrap"
          />
        </ScrollArea>
      )}
      {item.status === 'done' && item.result?.label_error && (
        <p className="text-sm text-amber-600 dark:text-amber-400">
          Speaker labels unavailable: {item.result.label_error}
        </p>
      )}
      {item.status === 'error' && item.message && (
        <p className="text-sm text-destructive">{item.message}</p>
      )}
    </>
  )
}

function FileQueueRow({
  item,
  copiedId,
  activeId,
  busy,
  onCopy,
  onRemove,
  onRetry,
  onRetryLabels,
}: {
  item: QueueItem
  copiedId: string | null
  activeId: string | null
  busy: boolean
  onCopy: (item: QueueItem) => void
  onRemove: (id: string) => void
  onRetry: (id: string) => void
  onRetryLabels: (id: string) => void
}) {
  return (
    <div className="flex flex-col gap-2 rounded-md border bg-muted/40 p-3">
      <div className="flex items-center gap-2 text-sm">
        <FileAudio className="size-4 shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 truncate">{item.name}</span>
        <FileQueueStatus item={item} />
        <FileQueueActions
          item={item}
          copiedId={copiedId}
          activeId={activeId}
          busy={busy}
          onCopy={onCopy}
          onRemove={onRemove}
          onRetry={onRetry}
          onRetryLabels={onRetryLabels}
        />
      </div>
      <FileQueueBody item={item} />
    </div>
  )
}

const LABELS_KEY = 'workspace:upload:labels'

const readStoredLabels = (): boolean => {
  try {
    return localStorage.getItem(LABELS_KEY) === '1'
  } catch {
    return false
  }
}

export function UploadAudio({ className }: { className?: string }) {
  const queue = useFileQueue()
  const {
    items,
    isPicking,
    isTranscribing,
    activeId,
    notice,
    queuedCount,
    completedCount,
    busy,
  } = queue
  const [copiedId, setCopiedId] = useState<string | null>(null)
  const [dragging, setDragging] = useState(false)
  const [labelsOn, setLabelsOn] = useState(readStoredLabels)
  const [labelsReady, setLabelsReady] = useState(false)

  // Queue state lives in the module store so runs survive tab/page switches.
  // The progress dispatcher is app-lifetime: first mount wins.
  useEffect(() => {
    ensureProgressDispatcher()
  }, [])

  // Per-tab labels switch, independent from the other tab. Hidden until the
  // diarization weights exist. Off by default; the user's explicit choice
  // persists per tab.
  useEffect(() => {
    let cancelled = false
    void diarizationModelStatus()
      .then((ready) => {
        if (!cancelled) setLabelsReady(ready)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])

  const handleLabelsChange = (value: boolean) => {
    setLabelsOn(value)
    try {
      localStorage.setItem(LABELS_KEY, value ? '1' : '0')
    } catch {
      // storage unavailable — choice lasts the session
    }
  }

  // OS-level file drop (Tauri drag-drop events carry real paths; the web
  // File objects from the dropzone input do not, so they are ignored here).
  useTauriSubscription((isCancelled) => {
    if (!isTauri()) return Promise.resolve(undefined)
    return import('@tauri-apps/api/webview').then(({ getCurrentWebview }) =>
      getCurrentWebview().onDragDropEvent((event) => {
        if (isCancelled()) return
        const payload = event.payload
        if (payload.type === 'drop') {
          setDragging(false)
          if (payload.paths.length > 0) queue.stagePaths(payload.paths)
        } else if (payload.type === 'leave') {
          setDragging(false)
        } else {
          setDragging(true)
        }
      }),
    )
  })

  const handleCopy = async (item: QueueItem) => {
    if (!item.result || item.result.transcript.length === 0) return
    await copyText(item.result.transcript)
    setCopiedId(item.id)
    window.setTimeout(() => {
      setCopiedId((current) => (current === item.id ? null : current))
    }, 1500)
  }

  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <FileAudio className="size-4 text-muted-foreground" />
          New transcription
          {completedCount > 0 && (
            <TooltipTip label={`Clear completed (${completedCount})`}>
              <Button
                variant="ghost"
                size="icon-sm"
                className="ml-auto shrink-0"
                aria-label={`Clear completed (${completedCount})`}
                onClick={queue.clearCompleted}
              >
                <Trash2 />
              </Button>
            </TooltipTip>
          )}
          {labelsReady && (
            <TooltipTip label="Speaker label transcript">
              <Switch
                checked={labelsOn}
                onCheckedChange={handleLabelsChange}
                aria-label="Toggle speaker labels for file imports"
                className={completedCount > 0 ? 'shrink-0' : 'ml-auto shrink-0'}
              />
            </TooltipTip>
          )}
        </CardTitle>
        <CardDescription>
          Drop audio files or browse your files.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <Dropzone
          noClick
          noKeyboard
          maxFiles={0}
          disabled={busy}
          onDrop={(files) => {
            if (!isTauri() && files.length > 0) {
              queue.setNotice('File import runs in the desktop app. Open the app to transcribe files.')
            }
          }}
          className={cn('border-dashed', dragging && 'border-primary bg-muted/40')}
        >
          <div className="flex flex-col items-center justify-center py-1 text-center">
            <div className="flex size-8 items-center justify-center rounded-full bg-muted text-muted-foreground">
              <Upload className="size-4" />
            </div>
            <p className="mt-2 text-sm font-semibold">Drag &amp; drop</p>
            <p className="mt-1 text-xs text-muted-foreground">
              {AUDIO_EXTENSIONS.join(', ').toUpperCase()}
            </p>
            <div className="my-3 flex w-full items-center gap-3" aria-hidden="true">
              <Separator className="flex-1" />
              <span className="text-xs text-muted-foreground">OR</span>
              <Separator className="flex-1" />
            </div>
            <Button
              variant="outline"
              onClick={() => void queue.browse()}
              disabled={busy}
              className="gap-1.5"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              {isPicking ? 'Picking…' : 'Browse files'}
            </Button>
            <p className="mt-2 text-xs text-muted-foreground">{MAX_FILE_LABEL}</p>
          </div>
        </Dropzone>

        {notice && (
          <Alert variant="destructive">
            <AlertTitle>Can&apos;t use that file</AlertTitle>
            <AlertDescription>{notice}</AlertDescription>
          </Alert>
        )}

        {items.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            No files yet. Drop files above or browse.
          </p>
        ) : (
          <ScrollArea viewportClassName="max-h-64">
            <div className="flex flex-col gap-2">
              {items.map((item) => (
                <FileQueueRow
                  key={item.id}
                  item={item}
                  copiedId={copiedId}
                  activeId={activeId}
                  busy={busy}
                  onCopy={handleCopy}
                  onRemove={queue.remove}
                  onRetry={(id) => void queue.retry(id, labelsOn)}
                  onRetryLabels={(id) => void queue.retryLabels(id)}
                />
              ))}
            </div>
          </ScrollArea>
        )}

        <Button
          size="lg"
          className="w-full"
          disabled={queuedCount === 0 || isTranscribing}
          onClick={() => void queue.transcribeAll(labelsOn)}
        >
          {isTranscribing ? 'Transcribing…' : 'Transcribe'}
        </Button>
      </CardContent>
    </Card>
  )
}

export default UploadAudio
