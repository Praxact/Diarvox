"use client"

import { useEffect, useState } from "react"
import { Check, Download, LoaderCircle, Users } from "lucide-react"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { InfoTip } from "@/components/shared/info-tip"
import { cn } from "@/lib/utils"
import {
  diarizationModelStatus,
  diarizationSupported,
  downloadDiarizationModel,
  isTauri,
} from "@/lib/tauri"

type Status =
  | "checking"
  | "ready"
  | "missing"
  | "downloading"
  | "unavailable"
  | "unsupported"

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

function statusLabel(status: Status, statusError: boolean): string {
  if (status === "unavailable") return "Desktop app only"
  if (status === "unsupported") return "Unavailable on this platform"
  if (status === "checking") return "Checking…"
  if (status === "downloading") return "Downloading…"
  if (status === "ready") return "Downloaded"
  return statusError ? "Check failed" : "Not downloaded"
}

function modelStatus(
  desktop: boolean,
  supported: boolean,
  checking: boolean,
  downloading: boolean,
  ready: boolean
): Status {
  if (!desktop) return "unavailable"
  if (checking) return "checking"
  if (!supported) return "unsupported"
  if (downloading) return "downloading"
  if (ready) return "ready"
  return "missing"
}

function SpeakerLabelsCard({ className }: { className?: string }) {
  const desktop = isTauri()
  const [checking, setChecking] = useState(desktop)
  const [supported, setSupported] = useState(true)
  const [ready, setReady] = useState(false)
  const [downloading, setDownloading] = useState(false)
  const [statusError, setStatusError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!desktop) return

    let cancelled = false
    void Promise.all([diarizationSupported(), diarizationModelStatus()])
      .then(([isSupported, isReady]) => {
        if (!cancelled) {
          setSupported(isSupported)
          setReady(isReady)
        }
      })
      .catch((readError: unknown) => {
        if (!cancelled) {
          setStatusError(
            `Couldn't check the speaker-labeling model. ${errorMessage(readError)}`
          )
        }
      })
      .finally(() => {
        if (!cancelled) setChecking(false)
      })

    return () => {
      cancelled = true
    }
  }, [desktop])

  const handleDownload = async () => {
    if (downloading) return

    setDownloading(true)
    setStatusError(null)
    setError(null)
    try {
      await downloadDiarizationModel()
      setReady(true)
    } catch (downloadError) {
      setError(errorMessage(downloadError))
    } finally {
      setDownloading(false)
    }
  }

  const status = modelStatus(desktop, supported, checking, downloading, ready)
  const badgeVariant =
    status === "ready"
      ? "secondary"
      : status === "missing" && statusError
        ? "destructive"
        : "outline"

  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Users className="size-4 text-muted-foreground" />
          Diarize speaker labels
          <InfoTip
            label="Diarize speaker labels"
            description="Labels workspace and meeting transcripts with Speaker 1, Speaker 2, and so on (up to 8). Local transcription runs fully on-device; cloud transcription uses a provider and model that returns timestamped segments. Each workspace tab and meeting has its own labels switch."
          />
        </CardTitle>
        <CardDescription>
          Optional speaker labeling for local and supported cloud transcripts.
          Download the on-device model once, then turn labels on per workspace
          tab or meeting.
        </CardDescription>
      </CardHeader>
      <CardContent className="grid gap-2">
        <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-sm font-medium">Model</span>
            <Badge variant={badgeVariant} aria-live="polite">
              {status === "checking" && (
                <LoaderCircle className="animate-spin" aria-hidden />
              )}
              {status === "downloading" && (
                <LoaderCircle className="animate-spin" aria-hidden />
              )}
              {status === "ready" && <Check aria-hidden />}
              {statusLabel(status, statusError !== null)}
            </Badge>
          </div>
          {status === "missing" && (
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => void handleDownload()}
            >
              <Download data-icon="inline-start" aria-hidden />
              Download speaker-labeling model (107 MB)
            </Button>
          )}
        </div>
        {statusError && (
          <p role="alert" className="text-xs break-words text-destructive">
            {statusError}
          </p>
        )}
        {error && (
          <p role="alert" className="text-xs break-words text-destructive">
            {error}
          </p>
        )}
      </CardContent>
    </Card>
  )
}

export default SpeakerLabelsCard
