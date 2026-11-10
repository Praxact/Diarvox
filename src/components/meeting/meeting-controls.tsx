"use client"

import { useState } from "react"
import {
  Headphones,
  Info,
  Loader2,
  Mic,
  Square,
  TriangleAlert,
} from "lucide-react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Checkbox } from "@/components/ui/checkbox"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import type { MeetingSpeakerMode } from "@/lib/tauri"
import { MeetingSpeakerModeControl } from "./meeting-speaker-mode"
import { formatMeetingClock, type MeetingPhase } from "./meeting-types"

/** Plain-language next step for the errors the capture path can raise. */
function recoveryHint(message: string): string {
  const lower = message.toLowerCase()
  if (lower.includes("acknowledge")) {
    return "Tick the recording notice, then start again."
  }
  if (lower.includes("already recording")) {
    return "Stop the current meeting first, then start a new one."
  }
  if (lower.includes("microphone") || lower.includes("input device")) {
    return "Connect a microphone, close apps that may be using it, then try again."
  }
  if (lower.includes("output") || lower.includes("speaker")) {
    return "Check that an output device is connected and set as the default, then try again."
  }
  return "Check your microphone and output device, then try again."
}

type MeetingControlsProps = {
  phase: MeetingPhase
  elapsedSecs: number
  consentAck: boolean
  speakers: MeetingSpeakerMode
  speakersError: string | null
  error: string | null
  notice: string | null
  onConsentChange: (checked: boolean) => void
  onSpeakersChange: (mode: MeetingSpeakerMode) => void
  onStart: () => void
  onStop: () => void
  onCancel: () => void
  onDismissError: () => void
}

export function MeetingControls({
  phase,
  elapsedSecs,
  consentAck,
  speakers,
  speakersError,
  error,
  notice,
  onConsentChange,
  onSpeakersChange,
  onStart,
  onStop,
  onCancel,
  onDismissError,
}: MeetingControlsProps) {
  const [confirmOpen, setConfirmOpen] = useState(false)
  const capturing = phase === "capturing"
  const stopping = phase === "stopping"
  const starting = phase === "starting"
  const startable = phase === "idle" || phase === "done"
  const canEditOptions = startable

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2 text-base">
          <Mic className="size-4 text-muted-foreground" />
          Meeting capture
        </CardTitle>
        <CardDescription>
          Record the computer&apos;s audio and your microphone, transcribe both
          on this device, and merge them into one labelled transcript.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {(capturing || stopping) && (
          <div className="flex items-center gap-2 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">
            <span role="status" className="flex items-center gap-2 font-medium">
              {stopping ? (
                <Loader2 className="size-3.5 animate-spin motion-reduce:animate-none" />
              ) : (
                <span className="relative flex size-2" aria-hidden="true">
                  <span className="absolute inline-flex size-full animate-ping rounded-full bg-destructive opacity-75 motion-reduce:animate-none" />
                  <span className="relative inline-flex size-2 rounded-full bg-destructive" />
                </span>
              )}
              {stopping ? "Stopping capture…" : "Recording"}
            </span>
            {!stopping && (
              <span className="text-destructive/80">Them and You</span>
            )}
            <span
              className="ml-auto tabular-nums"
              aria-label="Elapsed recording time"
            >
              {formatMeetingClock(elapsedSecs)}
            </span>
          </div>
        )}

        <MeetingSpeakerModeControl
          value={speakers}
          disabled={!canEditOptions}
          error={speakersError}
          onChange={onSpeakersChange}
        />

        <label className="flex items-start gap-3 rounded-lg border bg-muted/30 p-3 text-sm">
          <Checkbox
            checked={consentAck}
            onCheckedChange={(checked) => onConsentChange(checked === true)}
            disabled={!canEditOptions}
            className="mt-0.5"
          />
          <span className="flex flex-col gap-1">
            <span className="font-medium">
              Everyone in this meeting knows it is being transcribed
            </span>
            <span className="text-muted-foreground">
              OffRecord records the computer&apos;s audio and your microphone on
              this device. It does not join the call or send audio anywhere
              before transcription.
            </span>
          </span>
        </label>

        <Alert>
          <Headphones />
          <AlertTitle>Wear headphones</AlertTitle>
          <AlertDescription>
            Without headphones, remote audio leaks into your microphone and can
            appear twice in the transcript.
          </AlertDescription>
        </Alert>

        <p className="flex items-start gap-1.5 text-xs text-muted-foreground">
          <Info className="mt-0.5 size-3.5 shrink-0" />
          Microsoft Teams can suspend audio while its window is minimized. Keep
          the call visible if the Them meter stays flat.
        </p>

        {startable || starting ? (
          <Button
            size="lg"
            className="w-full gap-1.5"
            disabled={!consentAck || starting}
            onClick={onStart}
          >
            <Mic className="size-3.5" />
            {starting ? "Starting…" : "Start meeting capture"}
          </Button>
        ) : (
          <div className="flex gap-2">
            <Button
              size="lg"
              variant="destructive"
              className="flex-1 gap-1.5"
              disabled={stopping}
              onClick={onStop}
            >
              <Square className="size-3.5" />
              {stopping ? "Transcribing…" : "Stop and transcribe"}
            </Button>
            {capturing && (
              <Button
                size="lg"
                variant="outline"
                onClick={() => setConfirmOpen(true)}
              >
                Cancel
              </Button>
            )}
          </div>
        )}

        {error && (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertTitle>Meeting capture stopped</AlertTitle>
            <AlertDescription className="flex flex-col items-start gap-2">
              <span>{error}</span>
              <span className="text-xs">{recoveryHint(error)}</span>
              <Button variant="outline" size="sm" onClick={onDismissError}>
                Dismiss
              </Button>
            </AlertDescription>
          </Alert>
        )}

        {notice && (
          <Alert>
            <Info />
            <AlertTitle>Recording discarded</AlertTitle>
            <AlertDescription>{notice}</AlertDescription>
          </Alert>
        )}
      </CardContent>

      <Dialog open={confirmOpen} onOpenChange={setConfirmOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Discard this recording?</DialogTitle>
            <DialogDescription>
              Both audio channels are deleted without transcription. This cannot
              be undone.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmOpen(false)}>
              Keep recording
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setConfirmOpen(false)
                onCancel()
              }}
            >
              Discard recording
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  )
}
