"use client"

import { useEffect, useState } from 'react'
import { Link2, RotateCcw, Trash2, X } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Switch } from '@/components/ui/switch'
import { TooltipTip } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'
import { diarizationModelStatus } from '@/lib/tauri'
import { TranscriptionResultCard } from './transcription-result'
import {
  MAX_URLS,
  ensureProgressDispatcher,
  useUrlQueue,
} from './queue-store'

const LABELS_KEY = 'workspace:url:labels'

const readStoredLabels = (): boolean => {
  try {
    return localStorage.getItem(LABELS_KEY) === '1'
  } catch {
    return false
  }
}

export function UrlAudio({ className }: { className?: string }) {
  const queue = useUrlQueue()
  const { items, isTranscribing, notice, queuedCount, completedCount } = queue
  const [input, setInput] = useState('')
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

  const trimmed = input.trim()

  const handleAdd = () => {
    if (queue.add(input) > 0) setInput('')
  }

  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Link2 className="size-4 text-muted-foreground" />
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
                aria-label="Toggle speaker labels for URL imports"
                className={completedCount > 0 ? 'shrink-0' : 'ml-auto shrink-0'}
              />
            </TooltipTip>
          )}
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
                if (notice) queue.setNotice(null)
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
                        onClick={() => void queue.retry(item.id, labelsOn)}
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
                        onClick={() => void queue.retry(item.id, labelsOn)}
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
                      onClick={() => queue.remove(item.id)}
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

export default UrlAudio
