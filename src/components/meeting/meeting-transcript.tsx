"use client"

import { useState } from "react"
import {
  Check,
  Copy,
  Download,
  FileText,
  Loader2,
  TriangleAlert,
} from "lucide-react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { InfoTip } from "@/components/shared/info-tip"
import { Progress } from "@/components/ui/progress"
import { copyText, type MeetingResult } from "@/lib/tauri"
import { cn } from "@/lib/utils"
import {
  formatMeetingClock,
  type MeetingPhase,
  type MeetingStage,
} from "./meeting-types"

const STAGE_TEXT: Record<MeetingStage, string> = {
  transcribing: "Transcribing both channels…",
  labeling: "Labelling speakers…",
  merging: "Merging the transcript…",
}

const SPEAKER_TONES = [
  "bg-sky-500/10 text-sky-700 dark:text-sky-300",
  "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300",
  "bg-amber-500/10 text-amber-700 dark:text-amber-300",
  "bg-rose-500/10 text-rose-700 dark:text-rose-300",
  "bg-violet-500/10 text-violet-700 dark:text-violet-300",
  "bg-cyan-500/10 text-cyan-700 dark:text-cyan-300",
  "bg-orange-500/10 text-orange-700 dark:text-orange-300",
  "bg-pink-500/10 text-pink-700 dark:text-pink-300",
] as const

function speakerTone(speaker: string): string {
  if (speaker === "You") return "bg-primary/10 text-primary"
  const match = /^Speaker (\d+)$/.exec(speaker)
  if (!match) return "bg-muted text-muted-foreground"
  const index = (Number(match[1]) - 1) % SPEAKER_TONES.length
  return SPEAKER_TONES[index]
}

function transcriptMeta(result: MeetingResult): string {
  return [
    formatMeetingClock(result.audio_secs),
    `${result.channel_count} ${result.channel_count === 1 ? "channel" : "channels"}`,
    result.speaker_count > 0
      ? `${result.speaker_count} ${result.speaker_count === 1 ? "speaker" : "speakers"}`
      : null,
    `${(result.latency_ms / 1000).toFixed(1)}s to transcribe`,
  ]
    .filter(Boolean)
    .join(" · ")
}

function exportTranscript(result: MeetingResult) {
  const body =
    result.segments.length > 0
      ? result.segments
          .map((segment) => {
            const label = segment.speaker ? `${segment.speaker}: ` : ""
            return `[${formatMeetingClock(segment.start_secs)}] ${label}${segment.text}`
          })
          .join("\n")
      : result.transcript
  const blob = new Blob([body], { type: "text/plain;charset=utf-8" })
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement("a")
  anchor.href = url
  anchor.download = `meeting-${new Date().toISOString().slice(0, 10)}.txt`
  anchor.click()
  URL.revokeObjectURL(url)
}

function TranscriptActions({ result }: { result: MeetingResult }) {
  const [copied, setCopied] = useState(false)

  const handleCopy = async () => {
    await copyText(result.transcript)
    setCopied(true)
    window.setTimeout(() => setCopied(false), 1500)
  }

  return (
    <div className="flex items-center gap-1">
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label="Copy transcript"
        onClick={() => void handleCopy()}
      >
        {copied ? (
          <Check className="size-3.5" />
        ) : (
          <Copy className="size-3.5" />
        )}
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label="Export transcript as text"
        onClick={() => exportTranscript(result)}
      >
        <Download className="size-3.5" />
      </Button>
    </div>
  )
}

function SegmentList({ segments }: { segments: MeetingResult["segments"] }) {
  return (
    <ol className="flex max-h-96 flex-col gap-4 overflow-y-auto pr-1">
      {segments.map((segment, index) => (
        // react-doctor-disable-next-line react-doctor/no-array-index-as-key -- segments come from one immutable result: never reordered or spliced
        <li key={`${segment.start_secs}-${index}`} className="flex gap-3">
          <span className="w-11 shrink-0 pt-0.5 text-right text-xs tabular-nums text-muted-foreground">
            {formatMeetingClock(segment.start_secs)}
          </span>
          <div className="flex min-w-0 flex-col gap-1">
            {segment.speaker && (
              <Badge
                variant="outline"
                className={cn(
                  "w-fit border-transparent",
                  speakerTone(segment.speaker)
                )}
              >
                {segment.speaker}
              </Badge>
            )}
            <p className="text-sm leading-relaxed">{segment.text}</p>
          </div>
        </li>
      ))}
    </ol>
  )
}

function EmptyTranscript() {
  return (
    <div className="flex flex-col items-center justify-center gap-2 rounded-lg border border-dashed p-10 text-center">
      <FileText className="size-6 text-muted-foreground" />
      <p className="text-sm font-medium">No meeting transcript yet</p>
      <p className="max-w-sm text-xs text-muted-foreground">
        Start capture above. When you stop, both channels are transcribed and
        the merged result appears here. The audio is deleted afterwards unless
        you choose to keep it.
      </p>
    </div>
  )
}

function RecordingOutcome({ result }: { result: MeetingResult }) {
  if (result.recording_error) {
    return (
      <Alert variant="destructive">
        <TriangleAlert />
        <AlertTitle>Audio could not be kept</AlertTitle>
        <AlertDescription>
          {result.recording_error} Your transcript is still saved.
        </AlertDescription>
      </Alert>
    )
  }

  if (result.recording) {
    return (
      <div
        role="status"
        className="flex items-start gap-2 rounded-lg border bg-muted/20 px-3 py-2 text-xs leading-relaxed"
      >
        <Check
          className="mt-0.5 size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400"
          aria-hidden="true"
        />
        <p className="min-w-0 break-words text-muted-foreground">
          <span className="font-medium text-foreground">Audio kept.</span> Saved
          to{" "}
          <span className="break-all text-foreground">
            {result.recording.path}
          </span>
        </p>
      </div>
    )
  }

  return (
    <p className="text-xs text-muted-foreground">
      Audio is deleted after transcription. Only this text is kept.
    </p>
  )
}

/** Batch result, processing progress, and the empty state for the page. */
export function MeetingTranscript({
  phase,
  stage,
  result,
  className,
}: {
  phase: MeetingPhase
  stage: MeetingStage | null
  result: MeetingResult | null
  className?: string
}) {
  const processing = phase === "stopping"

  return (
    <Card className={cn(className)}>
      <CardHeader>
        <div className="flex items-start justify-between gap-2">
          <CardTitle className="flex items-center gap-2 text-base">
            <FileText className="size-4 text-muted-foreground" />
            Transcript
            <InfoTip
              label="Transcript"
              description="With timestamps, diarized meetings use You and Speaker 1, 2, 3; single-label meetings use You and Participant. Without timestamps, the transcript uses You and Participants sections."
            />
          </CardTitle>
          {result && result.transcript && (
            <TranscriptActions result={result} />
          )}
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {processing && (
          <div className="flex flex-col gap-2 rounded-lg border bg-muted/30 p-3">
            <span className="flex items-center gap-2 text-sm font-medium">
              <Loader2 className="size-3.5 animate-spin motion-reduce:animate-none" />
              {stage ? STAGE_TEXT[stage] : "Finishing capture…"}
            </span>
            <Progress value={null} aria-label="Transcription progress" />
          </div>
        )}

        {result ? (
          <>
            <span className="text-xs tabular-nums text-muted-foreground">
              {transcriptMeta(result)}
            </span>
            {result.label_error && (
              <Alert>
                <AlertTitle>Speaker labels unavailable</AlertTitle>
                <AlertDescription>{result.label_error}</AlertDescription>
              </Alert>
            )}
            {result.segments.length > 0 ? (
              <SegmentList segments={result.segments} />
            ) : (
              <p className="whitespace-pre-wrap text-sm leading-relaxed">
                {result.transcript || "Nothing was heard in this meeting."}
              </p>
            )}
            <RecordingOutcome result={result} />
          </>
        ) : (
          !processing && <EmptyTranscript />
        )}
      </CardContent>
    </Card>
  )
}
