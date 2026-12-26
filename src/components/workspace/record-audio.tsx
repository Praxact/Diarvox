"use client"

import { useCallback, useEffect, useRef, useState } from "react"
import { Check, Mic, Pause, Play, RotateCcw, TriangleAlert } from "lucide-react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { SaveAudioOption } from "@/components/shared/save-audio-option"
import { cn } from "@/lib/utils"
import {
  transcribeRecordedSamples,
  type RecordTranscriptionResult,
} from "@/lib/tauri"
import { TranscriptionResultCard } from "./transcription-result"

const BAR_COUNT = 96
const SILENCE_FLOOR = 0.04
const WAVEFORM_GAIN = 1.0

type RecStatus = "idle" | "recording" | "paused" | "denied"

const formatClock = (ms: number) => {
  const totalSecs = Math.floor(Math.max(0, ms) / 1000)
  return `${Math.floor(totalSecs / 60)}:${String(totalSecs % 60).padStart(2, "0")}`
}

const friendlyMicError = (error: unknown) => {
  if (error instanceof DOMException) {
    if (error.name === "NotAllowedError") {
      return "Microphone access was denied. Allow microphone access and try again."
    }
    if (
      error.name === "NotFoundError" ||
      error.name === "OverconstrainedError"
    ) {
      return "No microphone was found on this device."
    }
  }
  return error instanceof Error ? error.message : String(error)
}

// Browser blob -> 16kHz mono samples via Web Audio (same contract as the
// backend file path, which normalizes everything to 16k mono for Whisper).
async function decodeTo16kMono(blob: Blob): Promise<number[]> {
  const buffer = await blob.arrayBuffer()
  const Ctor =
    window.AudioContext ??
    (window as unknown as { webkitAudioContext?: typeof AudioContext })
      .webkitAudioContext
  if (!Ctor) throw new Error("Web Audio is not available in this window.")
  const ctx = new Ctor()
  try {
    const decoded = await ctx.decodeAudioData(buffer)
    const offline = new OfflineAudioContext(
      1,
      Math.max(1, Math.ceil(decoded.duration * 16000)),
      16000
    )
    const src = offline.createBufferSource()
    src.buffer = decoded
    src.connect(offline.destination)
    src.start()
    const rendered = await offline.startRendering()
    return Array.from(rendered.getChannelData(0))
  } finally {
    void ctx.close().catch(() => {})
  }
}

function RecordingWaveform({
  levels,
  recording,
}: {
  levels: number[]
  recording: boolean
}) {
  return (
    <div
      className="flex h-28 items-center gap-0.75 overflow-hidden"
      role="img"
      aria-label={recording ? "Live microphone levels" : "Microphone levels"}
    >
      {levels.map((level, index) => (
        <span
          key={index}
          className="min-w-0 flex-1 rounded-full bg-primary"
          style={{
            height: `${Math.max(SILENCE_FLOOR, Math.min(1, level)) * 100}%`,
          }}
        />
      ))}
    </div>
  )
}

function RecordingStatusRow({
  status,
  elapsedMs,
  onPause,
  onResume,
  onDiscard,
}: {
  status: RecStatus
  elapsedMs: number
  onPause: () => void
  onResume: () => void
  onDiscard: () => void
}) {
  const recording = status === "recording"
  const paused = status === "paused"
  return (
    <div className="flex items-center gap-2 text-sm">
      <TooltipProvider>
        {recording ? (
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="sm"
                  className="gap-1.5"
                  onClick={onPause}
                >
                  <Pause className="h-3.5 w-3.5" />
                  Recording
                </Button>
              }
            />
            <TooltipContent>Pause recording</TooltipContent>
          </Tooltip>
        ) : paused ? (
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="sm"
                  className="gap-1.5"
                  onClick={onResume}
                >
                  <Play className="h-3.5 w-3.5" />
                  Paused
                </Button>
              }
            />
            <TooltipContent>Resume recording</TooltipContent>
          </Tooltip>
        ) : (
          <span className="flex items-center gap-1.5 text-muted-foreground">
            <span
              className="size-2 rounded-full bg-muted-foreground"
              aria-hidden="true"
            />
            Idle
          </span>
        )}
        {paused && (
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="link"
                  size="sm"
                  className="gap-1.5 px-1 text-muted-foreground"
                  onClick={onDiscard}
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  Restart
                </Button>
              }
            />
            <TooltipContent>Discard and start over</TooltipContent>
          </Tooltip>
        )}
        <Tooltip>
          <TooltipTrigger
            render={
              <span className="ml-auto cursor-default text-muted-foreground tabular-nums">
                {formatClock(elapsedMs)}
              </span>
            }
          />
          <TooltipContent>Elapsed recording time</TooltipContent>
        </Tooltip>
      </TooltipProvider>
    </div>
  )
}

function RecordingOutcome({ result }: { result: RecordTranscriptionResult }) {
  if (result.recording_error) {
    return (
      <Alert variant="destructive">
        <TriangleAlert />
        <AlertTitle>Recording could not be saved</AlertTitle>
        <AlertDescription className="flex flex-col gap-1">
          <span>{result.recording_error}</span>
          <span>Your transcript is still available.</span>
        </AlertDescription>
      </Alert>
    )
  }

  if (!result.recording) return null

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
        <span className="font-medium text-foreground">Recording saved.</span>{" "}
        Saved to{" "}
        <span className="break-all text-foreground">
          {result.recording.path}
        </span>
      </p>
    </div>
  )
}

function RecordActionButton({
  status,
  starting,
  hasClip,
  isTranscribing,
  onStart,
  onTranscribe,
}: {
  status: RecStatus
  starting: boolean
  hasClip: boolean
  isTranscribing: boolean
  onStart: () => void
  onTranscribe: () => void
}) {
  if (isTranscribing) {
    return (
      <Button size="lg" className="w-full" disabled>
        Transcribing…
      </Button>
    )
  }
  if (status === "idle" || status === "denied") {
    return (
      <Button
        size="lg"
        className="w-full gap-1.5"
        disabled={starting}
        onClick={() => void onStart()}
      >
        <Mic className="h-3.5 w-3.5" />
        {starting ? "Starting…" : "Start recording"}
      </Button>
    )
  }
  return (
    <Button
      size="lg"
      className="w-full"
      disabled={!hasClip || isTranscribing}
      onClick={() => void onTranscribe()}
    >
      Transcribe
    </Button>
  )
}

export function RecordAudio({ className }: { className?: string }) {
  const [status, setStatus] = useState<RecStatus>("idle")
  const [starting, setStarting] = useState(false)
  const [levels, setLevels] = useState<number[]>(() =>
    new Array(BAR_COUNT).fill(0)
  )
  const [elapsedMs, setElapsedMs] = useState(0)
  const [micError, setMicError] = useState<string | null>(null)
  const [result, setResult] = useState<RecordTranscriptionResult | null>(null)
  const [keepRecording, setKeepRecording] = useState(false)
  const [transcribeError, setTranscribeError] = useState<string | null>(null)
  const [isTranscribing, setIsTranscribing] = useState(false)

  const streamRef = useRef<MediaStream | null>(null)
  const recorderRef = useRef<MediaRecorder | null>(null)
  const chunksRef = useRef<Blob[]>([])
  const ctxRef = useRef<AudioContext | null>(null)
  const analyserRef = useRef<AnalyserNode | null>(null)
  const rafRef = useRef(0)
  const activeSinceRef = useRef(0)
  const pausedTotalRef = useRef(0)
  const pausedAtRef = useRef(0)

  const stopGraph = useCallback(() => {
    cancelAnimationFrame(rafRef.current)
    if (recorderRef.current && recorderRef.current.state !== "inactive") {
      try {
        recorderRef.current.stop()
      } catch {
        // already stopped; teardown continues below
      }
    }
    recorderRef.current = null
    streamRef.current?.getTracks().forEach((track) => track.stop())
    streamRef.current = null
    if (ctxRef.current) {
      void ctxRef.current.close().catch(() => {})
      ctxRef.current = null
    }
    analyserRef.current = null
  }, [])

  // Full teardown when the tab unmounts.
  useEffect(() => stopGraph, [stopGraph])

  // Wall-clock timer, frozen while paused.
  useEffect(() => {
    if (status !== "recording") return
    const timer = window.setInterval(() => {
      setElapsedMs(Date.now() - activeSinceRef.current - pausedTotalRef.current)
    }, 250)
    return () => window.clearInterval(timer)
  }, [status])

  const pumpLevels = useCallback(() => {
    const analyser = analyserRef.current
    if (!analyser) return
    const data = new Uint8Array(analyser.fftSize)
    const tick = () => {
      analyser.getByteTimeDomainData(data)
      let peak = 0
      for (let i = 0; i < data.length; i += 2) {
        const v = Math.abs(data[i] - 128) / 128
        if (v > peak) peak = v
      }
      const boosted = Math.pow(Math.min(1, peak * WAVEFORM_GAIN), 0.8)
      setLevels((prev) => {
        const next =
          prev.length >= BAR_COUNT
            ? [...prev.slice(1), boosted]
            : [...prev, boosted]
        return next
      })
      rafRef.current = requestAnimationFrame(tick)
    }
    rafRef.current = requestAnimationFrame(tick)
  }, [])

  const startRecording = async () => {
    if (status === "recording" || starting) return
    setStarting(true)
    setMicError(null)
    setResult(null)
    setTranscribeError(null)
    chunksRef.current = []
    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true },
      })
      const Ctor =
        window.AudioContext ??
        (window as unknown as { webkitAudioContext?: typeof AudioContext })
          .webkitAudioContext
      if (!Ctor) throw new Error("Web Audio is not available in this window.")
      const ctx = new Ctor()
      const source = ctx.createMediaStreamSource(stream)
      const analyser = ctx.createAnalyser()
      analyser.fftSize = 2048
      source.connect(analyser)
      streamRef.current = stream
      ctxRef.current = ctx
      analyserRef.current = analyser
      const recorder = new MediaRecorder(stream)
      recorder.ondataavailable = (event) => {
        if (event.data.size > 0) chunksRef.current.push(event.data)
      }
      recorderRef.current = recorder
      recorder.start()
      activeSinceRef.current = Date.now()
      pausedTotalRef.current = 0
      pausedAtRef.current = 0
      setElapsedMs(0)
      setStatus("recording")
      pumpLevels()
    } catch (error: unknown) {
      setMicError(friendlyMicError(error))
      setStatus("denied")
      stopGraph()
    } finally {
      setStarting(false)
    }
  }

  const pauseRecording = () => {
    if (status !== "recording") return
    pausedAtRef.current = Date.now()
    try {
      if (recorderRef.current?.state === "recording") recorderRef.current.pause()
    } catch {
      // pause is best-effort; the timer still freezes below
    }
    streamRef.current?.getTracks().forEach((track) => {
      track.enabled = false
    })
    cancelAnimationFrame(rafRef.current)
    setStatus("paused")
  }

  const resumeRecording = () => {
    if (status !== "paused") return
    try {
      if (recorderRef.current?.state === "paused") recorderRef.current.resume()
    } catch {
      // resume is best-effort; the timer restarts below regardless
    }
    streamRef.current?.getTracks().forEach((track) => {
      track.enabled = true
    })
    pausedTotalRef.current += Date.now() - pausedAtRef.current
    setStatus("recording")
    pumpLevels()
  }

  const discardRecording = () => {
    stopGraph()
    chunksRef.current = []
    recorderRef.current = null
    pausedTotalRef.current = 0
    pausedAtRef.current = 0
    setElapsedMs(0)
    setLevels(new Array(BAR_COUNT).fill(0))
    setResult(null)
    setKeepRecording(false)
    setTranscribeError(null)
    setStatus("idle")
  }

  const handleTranscribe = async () => {
    if (isTranscribing) return
    setIsTranscribing(true)
    setTranscribeError(null)
    setResult(null)
    try {
      const recorder = recorderRef.current
      if (recorder && recorder.state !== "inactive") {
        await new Promise<void>((resolve) => {
          const done = () => resolve()
          recorder.addEventListener("stop", done, { once: true })
          try {
            recorder.stop()
          } catch {
            resolve()
          }
        })
      }
      const blob = new Blob(chunksRef.current, {
        type: recorderRef.current?.mimeType || "audio/webm",
      })
      if (blob.size === 0) throw new Error("Nothing recorded yet.")
      // Freeze capture now — the clip is sealed in the blob. Kill the mic
      // tracks, timer, and level pump so recording visibly stops here,
      // not minutes later when transcription finishes.
      stopGraph()
      setStatus("idle")
      const samples = await decodeTo16kMono(blob)
      if (samples.length === 0) throw new Error("Nothing recorded yet.")
      setResult(await transcribeRecordedSamples(samples, keepRecording))
    } catch (error: unknown) {
      setTranscribeError(error instanceof Error ? error.message : String(error))
    } finally {
      chunksRef.current = []
      stopGraph()
      setElapsedMs(0)
      setStatus("idle")
      setKeepRecording(false)
      setIsTranscribing(false)
    }
  }

  const recording = status === "recording"
  const paused = status === "paused"
  const hasClip = (recording || paused) && elapsedMs > 0
  const saveOptionLocked = starting || recording || paused || isTranscribing

  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Mic className="size-4 text-muted-foreground" />
          Record audio
        </CardTitle>
        <CardDescription>Capture audio from your microphone.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="flex flex-col gap-3 rounded-xl border bg-card p-4">
          <RecordingWaveform levels={levels} recording={recording} />
          <RecordingStatusRow
            status={status}
            elapsedMs={elapsedMs}
            onPause={pauseRecording}
            onResume={resumeRecording}
            onDiscard={discardRecording}
          />
        </div>

        <SaveAudioOption
          checked={keepRecording}
          disabled={saveOptionLocked}
          label="Save recording"
          infoLabel="Saving recordings"
          description="Saves one mono WAV in Diarvox's data folder on your computer until you delete it. Saved recordings can be played from History."
          onChange={setKeepRecording}
        />

        {micError && (
          <Alert variant="destructive">
            <AlertTitle>Microphone unavailable</AlertTitle>
            <AlertDescription className="flex flex-col items-start gap-2">
              {micError}
              <Button
                variant="outline"
                size="sm"
                onClick={() => void startRecording()}
              >
                Try again
              </Button>
            </AlertDescription>
          </Alert>
        )}

        <RecordActionButton
          status={status}
          starting={starting}
          hasClip={hasClip}
          isTranscribing={isTranscribing}
          onStart={startRecording}
          onTranscribe={handleTranscribe}
        />

        {transcribeError && (
          <span className="text-xs text-destructive">{transcribeError}</span>
        )}

        {result && (
          <>
            <TranscriptionResultCard result={result} />
            <RecordingOutcome result={result} />
          </>
        )}
      </CardContent>
    </Card>
  )
}

