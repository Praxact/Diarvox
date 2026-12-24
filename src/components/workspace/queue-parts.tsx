import type { ReactNode } from 'react'
import { Trash2 } from 'lucide-react'

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Switch } from '@/components/ui/switch'
import { TooltipTip } from '@/components/ui/tooltip'
import type {
  FileTranscriptionResult,
  SpeakerLabelAvailability,
} from '@/lib/tauri'
import { TranscriptionResultCard } from './transcription-result'

/** The fields QueueItem and UrlQueueItem share for their outcome rows. */
type Outcome = {
  status: string
  result?: FileTranscriptionResult
  message?: string
}

/**
 * Terminal-state rows for a queue item: the transcript, a failed speaker-label
 * pass, or a hard error. Identical for the file and URL tabs.
 */
export function QueueItemOutcome({ item }: { item: Outcome }) {
  return (
    <>
      {item.status === 'done' && item.result && (
        <TranscriptionResultCard result={item.result} />
      )}
      {item.status === 'done' && item.result?.label_error && (
        <p className="text-sm text-amber-600 dark:text-amber-400">
          {item.result.label_error}
        </p>
      )}
      {item.status === 'error' && item.message && (
        <p className="text-sm text-destructive">{item.message}</p>
      )}
    </>
  )
}

/** Per-item speaker-label switch. Stays visible but disabled with an
 * explanatory tooltip when the active model cannot produce labels. */
export function SpeakerLabelsSwitch({
  checked,
  onCheckedChange,
  ariaLabel,
  tip,
  availability,
}: {
  checked: boolean
  onCheckedChange: (value: boolean) => void
  ariaLabel: string
  tip: string
  availability: SpeakerLabelAvailability
}) {
  const unavailableReason =
    availability.reason ??
    'Speaker labels are unavailable for the current transcription model.'
  const control = (
    <Switch
      checked={checked}
      onCheckedChange={onCheckedChange}
      aria-label={ariaLabel}
      disabled={!availability.ready}
      className="shrink-0"
    />
  )
  return (
    <TooltipTip label={availability.ready ? tip : unavailableReason}>
      {availability.ready ? (
        control
      ) : (
        <span
          className="inline-flex shrink-0"
          tabIndex={0}
          aria-label={unavailableReason}
        >
          {control}
        </span>
      )}
    </TooltipTip>
  )
}

/** Card header shared by both tabs; only the icon and description differ. */
export function QueueCardHeader({
  icon,
  description,
  completedCount,
  onClearCompleted,
}: {
  icon: ReactNode
  description: string
  completedCount: number
  onClearCompleted: () => void
}) {
  return (
    <CardHeader className="pb-4">
      <CardTitle className="flex items-center gap-2 text-base">
        {icon}
        New transcription
        {completedCount > 0 && (
          <TooltipTip label={`Clear completed (${completedCount})`}>
            <Button
              variant="ghost"
              size="icon-sm"
              className="ml-auto shrink-0"
              aria-label={`Clear completed (${completedCount})`}
              onClick={onClearCompleted}
            >
              <Trash2 />
            </Button>
          </TooltipTip>
        )}
      </CardTitle>
      <CardDescription>{description}</CardDescription>
    </CardHeader>
  )
}

/** Rejection notice; the two tabs word it differently. */
export function QueueNotice({ title, message }: { title: string; message: string }) {
  return (
    <Alert variant="destructive">
      <AlertTitle>{title}</AlertTitle>
      <AlertDescription>{message}</AlertDescription>
    </Alert>
  )
}

/** Scrollable list of queue rows, or an empty-state line. */
export function QueueList({
  count,
  emptyText,
  children,
}: {
  count: number
  emptyText: string
  children: ReactNode
}) {
  if (count === 0) {
    return <p className="text-sm text-muted-foreground">{emptyText}</p>
  }
  return (
    <ScrollArea viewportClassName="max-h-64">
      <div className="flex flex-col gap-2 pr-3">{children}</div>
    </ScrollArea>
  )
}