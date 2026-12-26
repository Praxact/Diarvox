"use client"

import { useState } from "react"
import {
  Headphones,
  Info,
  Loader2,
  Mic,
  MicSignal,
  Square,
  TriangleAlert,
} from "lucide-react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Checkbox } from "@/components/ui/checkbox"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Separator } from "@/components/ui/separator"
import { InfoTip } from "@/components/shared/info-tip"
import { SaveAudioOption } from "@/components/shared/save-audio-option"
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
  keepAudio: boolean
  speakers: MeetingSpeakerMode
  speakersError: string | null
  error: string | null
  notice: string | null
  onConsentChange: (checked: boolean) => void
  onKeepAudioChange: (checked: boolean) => void
  onSpeakersChange: (mode: MeetingSpeakerMode) => void
  onStart: () => void
  onStop: () => void
  onCancel: () => void
  onDismissError: () => void
}

function RecordingStatus({
  stopping,
  elapsedSecs,
}: {
  stopping: boolean
  elapsedSecs: number
}) {
  return (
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
  )
}

function ConsentNotice({
  checked,
  disabled,
  onChange,
}: {
  checked: boolean
  disabled: boolean
  onChange: (checked: boolean) => void
}) {
  return (
    <label className="flex items-start gap-3 rounded-lg border bg-muted/30 p-3 text-sm">
      <Checkbox
        checked={checked}
        onCheckedChange={(value) => onChange(value === true)}
        disabled={disabled}
        className="mt-0.5"
      />
      <span className="flex items-center gap-1.5 font-medium">
        Record the meeting
        <InfoTip
          label="Recording notice"
          description="Disclose to everyone that the meeting is going to be recorded and transcribed"
        />
      </span>
    </label>
  )
}

function HeadphonesNotice() {
  return (
    <Alert>
      <Headphones />
      <AlertTitle>Wear headphones</AlertTitle>
      <AlertDescription>
        Without headphones, remote audio leaks into your microphone and can
        appear twice in the transcript.
      </AlertDescription>
    </Alert>
  )
}

function CaptureActions({
  phase,
  consentAck,
  onStart,
  onStop,
  onCancelRequest,
}: {
  phase: MeetingPhase
  consentAck: boolean
  onStart: () => void
  onStop: () => void
  onCancelRequest: () => void
}) {
  const capturing = phase === "capturing"
  const stopping = phase === "stopping"
  const starting = phase === "starting"
  const startable = phase === "idle" || phase === "done"

  if (startable || starting) {
    return (
      <Button
        size="lg"
        className="w-full gap-1.5"
        disabled={!consentAck || starting}
        onClick={onStart}
      >
        <Mic className="size-3.5" />
        {starting ? "Starting…" : "Start meeting capture"}
      </Button>
    )
  }

  return (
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
        <Button size="lg" variant="outline" onClick={onCancelRequest}>
          Cancel
        </Button>
      )}
    </div>
  )
}

function CaptureErrorAlert({
  error,
  onDismiss,
}: {
  error: string | null
  onDismiss: () => void
}) {
  if (!error) return null
  return (
    <Alert variant="destructive">
      <TriangleAlert />
      <AlertTitle>Meeting capture stopped</AlertTitle>
      <AlertDescription className="flex flex-col items-start gap-2">
        <span>{error}</span>
        <span className="text-xs">{recoveryHint(error)}</span>
        <Button variant="outline" size="sm" onClick={onDismiss}>
          Dismiss
        </Button>
      </AlertDescription>
    </Alert>
  )
}

function DiscardedNotice({ notice }: { notice: string | null }) {
  if (!notice) return null
  return (
    <Alert>
      <Info />
      <AlertTitle>Recording discarded</AlertTitle>
      <AlertDescription>{notice}</AlertDescription>
    </Alert>
  )
}

function DiscardDialog({
  open,
  onOpenChange,
  onConfirm,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onConfirm: () => void
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Discard this recording?</DialogTitle>
          <DialogDescription>
            Both audio channels are deleted without transcription, even if
            keeping audio is checked. This cannot be undone.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            Keep recording
          </Button>
          <Button
            variant="destructive"
            onClick={() => {
              onOpenChange(false)
              onConfirm()
            }}
          >
            Discard recording
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

export function MeetingControls({
  phase,
  elapsedSecs,
  consentAck,
  keepAudio,
  speakers,
  speakersError,
  error,
  notice,
  onConsentChange,
  onKeepAudioChange,
  onSpeakersChange,
  onStart,
  onStop,
  onCancel,
  onDismissError,
}: MeetingControlsProps) {
  const [confirmOpen, setConfirmOpen] = useState(false)
  const capturing = phase === "capturing"
  const stopping = phase === "stopping"
  const canEditOptions = phase === "idle" || phase === "done"

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2 text-base">
          <MicSignal className="size-4 text-muted-foreground" />
          Meeting capture
          <InfoTip
            label="Meeting capture"
            description="Record the computer's audio and your microphone, transcribe both on this device, and merge them into one labelled transcript."
          />
        </CardTitle>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {(capturing || stopping) && (
          <RecordingStatus stopping={stopping} elapsedSecs={elapsedSecs} />
        )}

        <MeetingSpeakerModeControl
          value={speakers}
          disabled={!canEditOptions}
          error={speakersError}
          onChange={onSpeakersChange}
        />

        <Separator />

        <div className="grid gap-2 sm:grid-cols-2">
          <ConsentNotice
            checked={consentAck}
            disabled={!canEditOptions}
            onChange={onConsentChange}
          />
          <SaveAudioOption
            checked={keepAudio}
            disabled={!canEditOptions}
            label="Save meeting audio"
            infoLabel="Saving meeting audio"
            description="Saves one stereo WAV in Diarvox's data folder on your computer until you delete it."
            onChange={onKeepAudioChange}
          />
        </div>

        <HeadphonesNotice />

        <CaptureActions
          phase={phase}
          consentAck={consentAck}
          onStart={onStart}
          onStop={onStop}
          onCancelRequest={() => setConfirmOpen(true)}
        />

        <CaptureErrorAlert error={error} onDismiss={onDismissError} />

        <DiscardedNotice notice={notice} />
      </CardContent>

      <DiscardDialog
        open={confirmOpen}
        onOpenChange={setConfirmOpen}
        onConfirm={onCancel}
      />
    </Card>
  )
}
