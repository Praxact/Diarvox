"use client"

import { useState } from 'react'
import { Check, Copy, FileAudio, FolderOpen, Upload, X } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Dropzone } from '@/components/ui/dropzone'
import { Progress } from '@/components/ui/progress'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Separator } from '@/components/ui/separator'
import {
  copyText,
  isTauri,
  listenTranscribeProgress,
  pickAudioFiles,
  transcribeAudioFile,
  type FileTranscriptionResult,
  type TranscribeProgress,
} from '@/lib/tauri'
import { useTauriSubscription } from '@/hooks/use-tauri-subscription'
import { cn } from '@/lib/utils'

const AUDIO_EXTENSIONS = ['wav', 'mp3', 'm4a', 'ogg'] as const
const MAX_FILE_LABEL = 'Up to 500 MB per file'

type QueueStatus = 'queued' | 'transcribing' | 'done' | 'error'

export type QueueItem = {
  id: string
  path: string
  name: string
  status: QueueStatus
  chunk: number
  chunks: number
  result?: FileTranscriptionResult
  message?: string
}

const newId = () =>
  globalThis.crypto?.randomUUID?.() ?? `file-${Date.now()}-${Math.floor(Math.random() * 1e6)}`

const basename = (path: string) => path.split(/[\\/]/).pop() ?? path

const isSupported = (path: string) => {
  const ext = path.split('.').pop()?.toLowerCase() ?? ''
  return (AUDIO_EXTENSIONS as readonly string[]).includes(ext)
}

export function UploadAudio({ className }: { className?: string }) {
  const [isPicking, setIsPicking] = useState(false)
  const [isTranscribing, setIsTranscribing] = useState(false)
  const [items, setItems] = useState<QueueItem[]>([])
  const [copiedId, setCopiedId] = useState<string | null>(null)
  const [dragging, setDragging] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [activeId, setActiveId] = useState<string | null>(null)

  const busy = isPicking || isTranscribing
  const queuedCount = items.filter((item) => item.status === 'queued').length

  const stagePaths = (paths: string[]) => {
    const valid = paths.filter(isSupported)
    const rejected = paths.length - valid.length
    if (valid.length > 0) {
      setItems((prev) => {
        const known = new Set(prev.map((item) => item.path))
        const fresh = valid
          .filter((path) => !known.has(path))
          .map((path) => {
            known.add(path)
            return {
              id: newId(),
              path,
              name: basename(path),
              status: 'queued' as const,
              chunk: 0,
              chunks: 0,
            }
          })
        return fresh.length > 0 ? [...prev, ...fresh] : prev
      })
    }
    setNotice(
      rejected > 0
        ? `Skipped ${rejected} unsupported ${rejected === 1 ? 'file' : 'files'}. Use: ${AUDIO_EXTENSIONS.join(', ')}`
        : null,
    )
  }

  // Progress events belong to the single in-flight file (runs are sequential).
  useTauriSubscription((isCancelled) => {
    if (!isTauri()) return Promise.resolve(undefined)
    return listenTranscribeProgress((progress: TranscribeProgress) => {
      if (isCancelled()) return
      setItems((prev) =>
        prev.map((item) =>
          item.status === 'transcribing'
            ? { ...item, chunk: progress.chunk, chunks: progress.chunks }
            : item,
        ),
      )
    })
  })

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
          if (payload.paths.length > 0) stagePaths(payload.paths)
        } else if (payload.type === 'leave') {
          setDragging(false)
        } else {
          setDragging(true)
        }
      }),
    )
  })

  const handleBrowse = async () => {
    setIsPicking(true)
    try {
      stagePaths(await pickAudioFiles())
    } finally {
      setIsPicking(false)
    }
  }

  const handleRemove = (id: string) => {
    setItems((prev) => prev.filter((item) => item.id !== id))
  }

  const handleTranscribe = async () => {
    const targets = items.filter((item) => item.status === 'queued')
    if (targets.length === 0 || isTranscribing) return
    setIsTranscribing(true)
    setNotice(null)
    for (const target of targets) {
      setActiveId(target.id)
      setItems((prev) =>
        prev.map((item) =>
          item.id === target.id ? { ...item, status: 'transcribing', chunk: 0, chunks: 0 } : item,
        ),
      )
      try {
        const result = await transcribeAudioFile(target.path)
        setItems((prev) =>
          prev.map((item) => (item.id === target.id ? { ...item, status: 'done', result } : item)),
        )
      } catch (error: unknown) {
        const message = error instanceof Error ? error.message : String(error)
        setItems((prev) =>
          prev.map((item) => (item.id === target.id ? { ...item, status: 'error', message } : item)),
        )
      }
    }
    setActiveId(null)
    setIsTranscribing(false)
  }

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
        </CardTitle>
        <CardDescription>
          Drop audio files or browse your files. {AUDIO_EXTENSIONS.join(', ').toUpperCase()}{' '}
          supported.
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
              setNotice('File import runs in the desktop app. Open the app to transcribe files.')
            }
          }}
          className={cn('border-dashed', dragging && 'border-primary bg-muted/40')}
        >
          <div className="flex flex-col items-center justify-center py-2 text-center">
            <div className="flex size-10 items-center justify-center rounded-full bg-muted text-muted-foreground">
              <Upload className="size-5" />
            </div>
            <p className="mt-3 font-semibold">Drag &amp; drop</p>
            <p className="mt-1 text-xs text-muted-foreground">
              {AUDIO_EXTENSIONS.join(', ').toUpperCase()}
            </p>
            <div className="my-4 flex w-full items-center gap-3" aria-hidden="true">
              <Separator className="flex-1" />
              <span className="text-xs text-muted-foreground">OR</span>
              <Separator className="flex-1" />
            </div>
            <Button
              variant="outline"
              onClick={() => void handleBrowse()}
              disabled={busy}
              className="gap-1.5"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              {isPicking ? 'Picking…' : 'Browse files'}
            </Button>
            <p className="mt-3 text-xs text-muted-foreground">{MAX_FILE_LABEL}</p>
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
                <div
                  key={item.id}
                  className="flex flex-col gap-2 rounded-md border bg-muted/40 p-3"
                >
                  <div className="flex items-center gap-2 text-sm">
                    <FileAudio className="size-4 shrink-0 text-muted-foreground" />
                    <span className="min-w-0 flex-1 truncate">{item.name}</span>
                    <span className="shrink-0 text-xs text-muted-foreground tabular-nums">
                      {item.status === 'queued' && 'Queued'}
                      {item.status === 'transcribing' &&
                        (item.chunks > 0 ? `Chunk ${item.chunk} of ${item.chunks}` : 'Starting…')}
                      {item.status === 'done' &&
                        item.result &&
                        `${item.result.audio_secs.toFixed(1)}s · ${item.result.chars} chars`}
                      {item.status === 'error' && 'Failed'}
                    </span>
                    {item.status === 'done' && item.result && (
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        className="shrink-0"
                        aria-label={`Copy transcript for ${item.name}`}
                        onClick={() => void handleCopy(item)}
                      >
                        {copiedId === item.id ? <Check /> : <Copy />}
                      </Button>
                    )}
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      className="shrink-0"
                      aria-label={`Remove ${item.name}`}
                      onClick={() => handleRemove(item.id)}
                      disabled={item.id === activeId}
                    >
                      <X />
                    </Button>
                  </div>
                  {item.status === 'transcribing' && (
                    <Progress
                      value={
                        item.chunks > 0 ? Math.round((item.chunk / item.chunks) * 100) : 0
                      }
                      aria-label={`Transcription progress for ${item.name}`}
                    />
                  )}
                  {item.status === 'done' && item.result && (
                    <p className="text-sm whitespace-pre-wrap">
                      {item.result.transcript.length > 0
                        ? item.result.transcript
                        : 'No speech detected.'}
                    </p>
                  )}
                  {item.status === 'error' && item.message && (
                    <p className="text-sm text-destructive">{item.message}</p>
                  )}
                </div>
              ))}
            </div>
          </ScrollArea>
        )}

        <Button
          size="lg"
          className="w-full"
          disabled={queuedCount === 0 || isTranscribing}
          onClick={() => void handleTranscribe()}
        >
          {isTranscribing ? 'Transcribing…' : 'Transcribe'}
        </Button>
      </CardContent>
    </Card>
  )
}

export default UploadAudio
