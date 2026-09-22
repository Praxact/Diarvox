"use client"

import { useCallback, useEffect, useRef, useState } from "react"
import { Check, Copy, Mic, Pause, Play, RotateCcw } from "lucide-react"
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
import { cn } from "@/lib/utils"
import {
  copyText,
  transcribeRecordedSamples,
  type FileTranscriptionResult,
} from "@/lib/tauri"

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

export function RecordAudio({ className }: { className?: string }) {
  const [status, setStatus] = useState<RecStatus>("idle")
  const [starting, setStarting] = useState(false)
  const [levels, setLevels] = useState<number[]>(() =>
    new Array(BAR_COUNT).fill(0)
  )
  const [elapsedMs, setElapsedMs] = useState(0)
  const [micError, setMicError] = useState<string | null>(null)
  const [result, setResult] = useState<FileTranscriptionResult | null>(null)
  const [transcribeError, setTranscribeError] = useState<string | null>(null)
  const [isTranscribing, setIsTranscribing] = useState(false)
  const [copied, setCopied] = useState(false)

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
    setCopied(false)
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
    setTranscribeError(null)
    setCopied(false)
    setStatus("idle")
  }

  // Browser blob -> 16kHz mono samples via Web Audio (same contract as the
  // backend file path, which normalizes everything to 16k mono for Whisper).
  const decodeTo16kMono = async (blob: Blob): Promise<number[]> => {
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

  const handleTranscribe = async () => {
    if (isTranscribing) return
    setIsTranscribing(true)
    setTranscribeError(null)
    setResult(null)
    setCopied(false)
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
      setResult(await transcribeRecordedSamples(samples))
    } catch (error: unknown) {
      setTranscribeError(error instanceof Error ? error.message : String(error))
    } finally {
      chunksRef.current = []
      stopGraph()
      setElapsedMs(0)
      setStatus("idle")
      setIsTranscribing(false)
    }
  }

  const handleCopyResult = async () => {
    if (!result || result.transcript.length === 0) return
    await copyText(result.transcript)
    setCopied(true)
    window.setTimeout(() => setCopied(false), 1500)
  }

  const recording = status === "recording"
  const paused = status === "paused"
  const hasClip = (recording || paused) && elapsedMs > 0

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
          <div
            className="flex h-28 items-center gap-0.75 overflow-hidden"
            role="img"
            aria-label={
              recording ? "Live microphone levels" : "Microphone levels"
            }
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
                        onClick={pauseRecording}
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
                        onClick={resumeRecording}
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
                        onClick={discardRecording}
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
        </div>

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

        {isTranscribing ? (
          <Button size="lg" className="w-full" disabled>
            Transcribing…
          </Button>
        ) : status === "idle" || status === "denied" ? (
          <Button
            size="lg"
            className="w-full gap-1.5"
            disabled={starting}
            onClick={() => void startRecording()}
          >
            <Mic className="h-3.5 w-3.5" />
            {starting ? "Starting…" : "Start recording"}
          </Button>
        ) : (
          <Button
            size="lg"
            className="w-full"
            disabled={!hasClip || isTranscribing}
            onClick={() => void handleTranscribe()}
          >
            {isTranscribing ? "Transcribing…" : "Transcribe"}
          </Button>
        )}

        {transcribeError && (
          <span className="text-xs text-destructive">{transcribeError}</span>
        )}

        {result && (
          <div className="flex flex-col gap-1 rounded-md border bg-muted/30 p-3">
            <div className="flex items-start justify-between gap-2">
              <span className="text-sm">
                {result.transcript || "(nothing heard)"}
              </span>
              {result.transcript && (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  aria-label="Copy transcript"
                  className="shrink-0"
                  onClick={() => void handleCopyResult()}
                >
                  {copied ? (
                    <Check className="h-3.5 w-3.5" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                </Button>
              )}
            </div>
            <span className="text-xs tabular-nums text-muted-foreground">
              {result.audio_secs.toFixed(1)}s transcribe
            </span>
          </div>
        )}
      </CardContent>
    </Card>
  )
}

export default RecordAudio
