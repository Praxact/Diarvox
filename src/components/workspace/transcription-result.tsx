"use client"

import { useState } from "react"
import { Check, Copy } from "lucide-react"
import { Button } from "@/components/ui/button"
import { SpeakerTranscript } from "@/components/shared/speaker-transcript"
import { copyText, type FileTranscriptionResult } from "@/lib/tauri"

export function TranscriptionResultCard({
  result,
}: {
  result: FileTranscriptionResult
}) {
  const [copied, setCopied] = useState(false)

  const handleCopy = async () => {
    if (!result || result.transcript.length === 0) return
    await copyText(result.transcript)
    setCopied(true)
    window.setTimeout(() => setCopied(false), 1500)
  }

  return (
    <div className="flex flex-col gap-1 rounded-md border bg-muted/30 p-3">
      <div className="flex items-start justify-between gap-2">
        <SpeakerTranscript transcript={result.transcript} className="text-sm" />
        {result.transcript && (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label="Copy transcript"
            className="shrink-0"
            onClick={() => void handleCopy()}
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
        {result.audio_secs.toFixed(1)}s · {result.chars} chars
      </span>
    </div>
  )
}

export default TranscriptionResultCard
