"use client"

import { Separator } from '@/components/ui/separator'
import { cn } from '@/lib/utils'

// Label-only palette (body text stays default): index by speaker number.
const SPEAKER_COLORS = [
  'text-sky-600 dark:text-sky-400',
  'text-emerald-600 dark:text-emerald-400',
  'text-amber-600 dark:text-amber-400',
  'text-rose-600 dark:text-rose-400',
  'text-violet-600 dark:text-violet-400',
  'text-cyan-600 dark:text-cyan-400',
  'text-orange-600 dark:text-orange-400',
  'text-pink-600 dark:text-pink-400',
] as const

type SpeakerBlock = {
  speaker: number | null
  timestamp: string | null
  text: string
}

// Optional timestamp keeps pre-timestamp history entries renderable.
const SPEAKER_LINE = /^(?:\[(\d{1,2}:\d{2}(?::\d{2})?)\]\s+)?Speaker (\d+):\s?(.*)$/

function parseSpeakerBlocks(transcript: string): SpeakerBlock[] {
  const blocks: SpeakerBlock[] = []
  for (const line of transcript.split('\n')) {
    const match = line.match(SPEAKER_LINE)
    if (match) {
      blocks.push({
        speaker: Number(match[2]),
        timestamp: match[1] ?? null,
        text: match[3],
      })
    } else if (line.trim()) {
      const last = blocks[blocks.length - 1]
      if (last) {
        last.text += `\n${line}`
      } else {
        blocks.push({ speaker: null, timestamp: null, text: line })
      }
    }
  }
  return blocks.filter((block) => block.text.trim().length > 0)
}

function speakerColor(speaker: number): string {
  return SPEAKER_COLORS[(speaker - 1) % SPEAKER_COLORS.length]
}

/** Renders a transcript with color-coded `Speaker N:` labels separated by
 * dividers. Optional leading `[mm:ss]` timestamps render as muted digits so
 * older square-bracket-free speaker lines stay compatible. Plain transcripts
 * (no labels) render as-is, unchanged. */
export function SpeakerTranscript({
  transcript,
  className,
}: {
  transcript: string
  className?: string
}) {
  const blocks = parseSpeakerBlocks(transcript)
  if (blocks.every((block) => block.speaker === null)) {
    return <span className={className}>{transcript || '(nothing heard)'}</span>
  }
  return (
    <div className={cn('flex flex-col gap-2', className)}>
      {blocks.map((block, index) => (
        // react-doctor-disable-next-line react-doctor/no-array-index-as-key -- blocks derive synchronously from a fixed string: never reordered, filtered, or spliced, so the index is stable
        <div key={`${block.speaker}-${index}`} className="flex flex-col gap-2">
          {index > 0 && <Separator />}
          {block.speaker === null ? (
            <span>{block.text}</span>
          ) : (
            <p>
              {block.timestamp && (
                <span className="mr-1.5 text-xs tabular-nums text-muted-foreground">
                  [{block.timestamp}]
                </span>
              )}
              <span className={cn('font-semibold', speakerColor(block.speaker))}>
                Speaker {block.speaker}:
              </span>{' '}
              <span>{block.text}</span>
            </p>
          )}
        </div>
      ))}
    </div>
  )
}

