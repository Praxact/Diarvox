"use client"

import { useEffect, useState } from 'react'
import { Info, Link2, RotateCcw, X } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { TooltipTip } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'
import { useLabelsReady } from '@/hooks/use-labels-ready'
import {
  QueueCardHeader,
  QueueItemOutcome,
  QueueList,
  QueueNotice,
  SpeakerLabelsSwitch,
} from './queue-parts'
import {
  MAX_URLS,
  ensureProgressDispatcher,
  useUrlQueue,
} from './queue-store'

export function UrlAudio({ className }: { className?: string }) {
  const queue = useUrlQueue()
  const { items, isTranscribing, notice, queuedCount, completedCount } = queue
  const [input, setInput] = useState('')
  const labelAvailability = useLabelsReady()

  // Queue state lives in the module store so runs survive tab/page switches.
  // The progress dispatcher is app-lifetime: first mount wins.
  useEffect(() => {
    ensureProgressDispatcher()
  }, [])

  const trimmed = input.trim()

  const handleAdd = () => {
    if (queue.add(input) > 0) setInput('')
  }

  return (
    <Card className={cn(className)}>
      <QueueCardHeader
        icon={<Link2 className="size-4 text-muted-foreground" />}
        description="Paste a direct link to an audio or video file."
        completedCount={completedCount}
        onClearCompleted={queue.clearCompleted}
      />
      <CardContent className="flex flex-col gap-4">
        <div className="flex flex-col gap-2">
          <div className="flex items-center gap-2">
            <Label htmlFor="url-audio-input">Import from URL</Label>
            <TooltipTip
              label={`Add one at a time, or paste several links separated by spaces or new lines. Up to ${MAX_URLS} URLs.`}
            >
              <Button
                type="button"
                variant="ghost"
                size="icon-xs"
                aria-label="About importing from URLs"
                className="text-muted-foreground"
              >
                <Info aria-hidden />
              </Button>
            </TooltipTip>
          </div>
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
              disabled={!trimmed}
              className="shrink-0"
            >
              Add
            </Button>
          </div>
        </div>

        {notice && (
          <QueueNotice title="Can't use that URL" message={notice} />
        )}

        <QueueList count={items.length} emptyText="No URLs yet. Add links above to build a batch.">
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
                    {item.status === 'queued' && (
                      <SpeakerLabelsSwitch
                        checked={item.wantLabels}
                        onCheckedChange={(value) => queue.setItemLabels(item.id, value)}
                        ariaLabel={`Speaker labels for ${item.url}`}
                        tip="Speaker labels for this link"
                        availability={labelAvailability}
                      />
                    )}
                    {item.status === 'error' && (
                      <Button
                        variant="outline"
                        size="sm"
                        className="shrink-0 gap-1"
                        aria-label={`Retry ${item.url}`}
                        onClick={() => void queue.retry(item.id)}
                        disabled={isTranscribing}
                      >
                        <RotateCcw />
                        Retry
                      </Button>
                    )}
                    {item.status === 'done' &&
                      item.result?.label_error &&
                      item.result.segments.length > 0 && (
                        <Button
                          variant="outline"
                          size="sm"
                          className="shrink-0 gap-1"
                          aria-label={`Retry speaker labels for ${item.url}`}
                          onClick={() => void queue.retry(item.id)}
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
                  <QueueItemOutcome item={item} />
                </div>
              ))}
        </QueueList>

        <Button
          size="lg"
          className="w-full"
          disabled={queuedCount === 0 || isTranscribing}
          onClick={() => void queue.transcribeAll()}
        >
          {isTranscribing ? 'Transcribing…' : 'Transcribe'}
        </Button>
      </CardContent>
    </Card>
  )
}

