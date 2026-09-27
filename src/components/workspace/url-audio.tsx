"use client"

import { useState } from 'react'
import { Link2, RotateCcw, X } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { ScrollArea } from '@/components/ui/scroll-area'
import { cn } from '@/lib/utils'
import {
  isTauri,
  listenTranscribeProgress,
  transcribeAudioUrl,
  type FileTranscriptionResult,
  type TranscribeProgress,
} from '@/lib/tauri'
import { useTauriSubscription } from '@/hooks/use-tauri-subscription'
import { TranscriptionResultCard } from './transcription-result'

const MAX_URLS = 10
const URL_AUDIO_EXTENSIONS = ['wav', 'mp3', 'm4a', 'ogg', 'mp4', 'aac', 'flac'] as const

type UrlQueueStatus = 'queued' | 'active' | 'done' | 'error'

export type UrlQueueItem = {
  id: string
  url: string
  status: UrlQueueStatus
  labeling: boolean
  result?: FileTranscriptionResult
  message?: string
}

const newId = () =>
  globalThis.crypto?.randomUUID?.() ?? `url-${Date.now()}-${Math.floor(Math.random() * 1e6)}`

const getUrlError = (candidate: string): string | null => {
  let parsed: URL
  try {
    parsed = new URL(candidate)
  } catch {
    return 'Enter a valid http(s) URL.'
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return 'Enter a valid http(s) URL.'
  }
  const ext = parsed.pathname.split('.').pop()?.toLowerCase().split(/[?#]/)[0] ?? ''
  if (!(URL_AUDIO_EXTENSIONS as readonly string[]).includes(ext)) {
    return `URL must end in a supported audio type — use one of: ${URL_AUDIO_EXTENSIONS.join(', ')}`
  }
  return null
}

const splitCandidates = (raw: string): string[] =>
  raw
    .split(/[\s,]+/)
    .map((part) => part.trim())
    .filter((part) => part.length > 0)

export function UrlAudio({ className }: { className?: string }) {
  const [input, setInput] = useState('')
  const [items, setItems] = useState<UrlQueueItem[]>([])
  const [notice, setNotice] = useState<string | null>(null)
  const [isTranscribing, setIsTranscribing] = useState(false)

  const trimmed = input.trim()
  const queuedCount = items.filter((item) => item.status === 'queued').length
  const completedCount = items.filter(
    (item) => item.status === 'done' || item.status === 'error',
  ).length

  // Labeling-stage signal only (no chunk bars — the active row stays
  // indeterminate per the v1 contract). Runs are sequential, so the flag
  // belongs to the single in-flight item.
  useTauriSubscription((isCancelled) => {
    if (!isTauri()) return Promise.resolve(undefined)
    return listenTranscribeProgress((progress: TranscribeProgress) => {
      if (isCancelled()) return
      setItems((prev) =>
        prev.map((item) =>
          item.status === 'active' ? { ...item, labeling: progress.status === 'labeling' } : item,
        ),
      )
    })
  })

  const handleAdd = () => {
    const candidates = splitCandidates(input)
    if (candidates.length === 0) {
      setNotice('Paste a URL first.')
      return
    }
    if (items.length >= MAX_URLS) {
      setNotice(`Queue is capped at ${MAX_URLS} URLs. Remove one to add another.`)
      return
    }
    const known = new Set(items.map((item) => item.url))
    const fresh: string[] = []
    let invalidCount = 0
    let firstInvalid: string | null = null
    for (const candidate of candidates) {
      if (known.has(candidate)) continue
      const err = getUrlError(candidate)
      if (err) {
        invalidCount += 1
        if (!firstInvalid) firstInvalid = err
        continue
      }
      known.add(candidate)
      fresh.push(candidate)
    }
    const available = MAX_URLS - items.length
    const capped = fresh.length > available
    const toAdd = fresh.slice(0, available)
    if (toAdd.length > 0) {
      setItems((prev) => [
        ...prev,
        ...toAdd.map((url) => ({ id: newId(), url, status: 'queued' as const, labeling: false })),
      ])
      setInput('')
    }
    if (capped) {
      setNotice(`Queue is capped at ${MAX_URLS} URLs. Only the first ${available} were added.`)
    } else if (invalidCount > 0) {
      setNotice(
        candidates.length === 1 && firstInvalid
          ? firstInvalid
          : `Skipped ${invalidCount} invalid ${invalidCount === 1 ? 'URL' : 'URLs'}. ${firstInvalid ?? ''}`.trim(),
      )
    } else if (toAdd.length === 0) {
      setNotice('Those URLs are already in the queue.')
    } else {
      setNotice(null)
    }
  }

  const handleTranscribeAll = async () => {
    const targets = items.filter((item) => item.status === 'queued')
    if (targets.length === 0 || isTranscribing) return
    setIsTranscribing(true)
    setNotice(null)
    for (const target of targets) {
      setItems((prev) =>
        prev.map((item) =>
          item.id === target.id ? { ...item, status: 'active', labeling: false } : item,
        ),
      )
      try {
        // react-doctor-disable-next-line react-doctor/async-await-in-loop -- sequential by design: whisper-cli is single-flight; parallel runs contend CPU/VRAM
        const result = await transcribeAudioUrl(target.url)
        setItems((prev) =>
          prev.map((item) =>
            item.id === target.id ? { ...item, status: 'done', result, labeling: false } : item,
          ),
        )
      } catch (e: unknown) {
        const message = e instanceof Error ? e.message : String(e)
        setItems((prev) =>
          prev.map((item) =>
            item.id === target.id
              ? { ...item, status: 'error', message, labeling: false }
              : item,
          ),
        )
      }
    }
    setIsTranscribing(false)
  }

  const handleRemove = (id: string) => {
    setItems((prev) => prev.filter((item) => item.id !== id))
  }

  // Full re-run for failed items AND for done items whose labels failed:
  // the staged download is deleted after each attempt, so a labels-only
  // retry is impossible here (unlike the file tab, which reuses its path).
  const handleRetry = async (id: string) => {
    if (isTranscribing) return
    const target = items.find((item) => item.id === id)
    const isLabelRetry =
      target?.status === 'done' && !!target.result?.label_error
    if (!target || (target.status !== 'error' && !isLabelRetry)) return
    setIsTranscribing(true)
    setNotice(null)
    setItems((prev) =>
      prev.map((item) =>
        item.id === id
          ? { ...item, status: 'active', message: undefined, labeling: false }
          : item,
      ),
    )
    try {
      const result = await transcribeAudioUrl(target.url)
      setItems((prev) =>
        prev.map((item) =>
          item.id === id
            ? { ...item, status: 'done', result, message: undefined, labeling: false }
            : item,
        ),
      )
    } catch (e: unknown) {
      const message = e instanceof Error ? e.message : String(e)
      setItems((prev) =>
        prev.map((item) =>
          item.id === id ? { ...item, status: 'error', message, labeling: false } : item,
        ),
      )
    } finally {
      setIsTranscribing(false)
    }
  }

  const handleClearCompleted = () => {
    setItems((prev) => prev.filter((item) => item.status !== 'done' && item.status !== 'error'))
  }

  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Link2 className="size-4 text-muted-foreground" />
          New transcription
        </CardTitle>
        <CardDescription>Paste a direct link to an audio or video file.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="flex flex-col gap-2">
          <Label htmlFor="url-audio-input">Import from URL</Label>
          <div className="flex gap-2">
            <Input
              id="url-audio-input"
              inputMode="url"
              autoComplete="off"
              placeholder="Enter a direct link to an audio or video file"
              value={input}
              aria-invalid={notice ? true : undefined}
              onChange={(event) => {
                setInput(event.target.value)
                if (notice) setNotice(null)
              }}
              onKeyDown={(event) => {
                if (event.key === 'Enter') handleAdd()
              }}
              className="flex-1"
            />
            <Button
              variant="outline"
              onClick={handleAdd}
              disabled={!trimmed || isTranscribing}
              className="shrink-0"
            >
              Add
            </Button>
          </div>
          <p className="text-xs text-muted-foreground">
            Add one at a time, or paste several links separated by spaces or new lines. Up to{' '}
            {MAX_URLS} URLs.
          </p>
        </div>

        {notice && (
          <Alert variant="destructive">
            <AlertTitle>Can&apos;t use that URL</AlertTitle>
            <AlertDescription>{notice}</AlertDescription>
          </Alert>
        )}

        {items.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            No URLs yet. Add links above to build a batch.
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
                    <Link2 className="size-4 shrink-0 text-muted-foreground" />
                    <span className="min-w-0 flex-1 truncate" title={item.url}>
                      {item.url}
                    </span>
                    {item.status === 'queued' && <Badge variant="secondary">Queued</Badge>}
                    {item.status === 'active' && <Badge variant="default">Active</Badge>}
                    {item.status === 'done' && <Badge variant="outline">Done</Badge>}
                    {item.status === 'error' && <Badge variant="destructive">Failed</Badge>}
                    {item.status === 'error' && (
                      <Button
                        variant="outline"
                        size="sm"
                        className="shrink-0 gap-1"
                        aria-label={`Retry ${item.url}`}
                        onClick={() => void handleRetry(item.id)}
                        disabled={isTranscribing}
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
                        aria-label={`Retry speaker labels for ${item.url}`}
                        onClick={() => void handleRetry(item.id)}
                        disabled={isTranscribing}
                      >
                        <RotateCcw />
                        Retry labels
                      </Button>
                    )}
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      className="shrink-0"
                      aria-label={`Remove ${item.url}`}
                      onClick={() => handleRemove(item.id)}
                      disabled={item.status === 'active'}
                    >
                      <X />
                    </Button>
                  </div>
                  {item.status === 'active' && (
                    <p className="text-xs text-muted-foreground">
                      {item.labeling ? 'Labeling speakers…' : 'Transcribing…'}
                    </p>
                  )}
                  {item.status === 'done' && item.result && (
                    <TranscriptionResultCard result={item.result} />
                  )}
                  {item.status === 'done' && item.result?.label_error && (
                    <p className="text-sm text-amber-600 dark:text-amber-400">
                      Speaker labels unavailable: {item.result.label_error}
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

        {completedCount > 0 && (
          <Button
            variant="ghost"
            className="w-full"
            onClick={handleClearCompleted}
          >
            Clear completed ({completedCount})
          </Button>
        )}

        <Button
          size="lg"
          className="w-full"
          disabled={queuedCount === 0 || isTranscribing}
          onClick={() => void handleTranscribeAll()}
        >
          {isTranscribing ? 'Transcribing…' : 'Transcribe'}
        </Button>
      </CardContent>
    </Card>
  )
}

export default UrlAudio
