"use client"

import { useState } from 'react'
import { Check, Copy, Link2 } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { cn } from '@/lib/utils'
import {
  copyText,
  transcribeAudioUrl,
  type FileTranscriptionResult,
} from '@/lib/tauri'

export function UrlAudio({ className }: { className?: string }) {
  const [url, setUrl] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [result, setResult] = useState<FileTranscriptionResult | null>(null)
  const [isImporting, setIsImporting] = useState(false)
  const [copied, setCopied] = useState(false)

  const trimmed = url.trim()

  const handleImport = async () => {
    if (!trimmed) {
      setError('Paste a URL first.')
      return
    }
    try {
      const parsed = new URL(trimmed)
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') throw new Error()
    } catch {
      setError('Enter a valid http(s) URL.')
      return
    }
    setError(null)
    setResult(null)
    setCopied(false)
    setIsImporting(true)
    try {
      setResult(await transcribeAudioUrl(trimmed))
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setIsImporting(false)
    }
  }

  const handleCopyResult = async () => {
    if (!result || result.transcript.length === 0) return
    await copyText(result.transcript)
    setCopied(true)
    window.setTimeout(() => setCopied(false), 1500)
  }

  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Link2 className="size-4 text-muted-foreground" />
          New transcription
        </CardTitle>
        <CardDescription>Paste a direct link to an audio or video file.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="flex flex-col gap-2">
          <Label htmlFor="url-audio-input">Import from URL</Label>
          <Input
            id="url-audio-input"
            inputMode="url"
            autoComplete="off"
            placeholder="Enter a direct link to an audio or video file"
            value={url}
            aria-invalid={error ? true : undefined}
            onChange={(event) => {
              setUrl(event.target.value)
              if (error) setError(null)
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter') handleImport()
            }}
          />
        </div>

        {error && (
          <Alert variant="destructive">
            <AlertTitle>Can&apos;t use that URL</AlertTitle>
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}

        <Button
          size="lg"
          className="w-full"
          disabled={!trimmed || isImporting}
          onClick={() => void handleImport()}
        >
          {isImporting ? 'Transcribing…' : 'Transcribe'}
        </Button>

        {result && (
          <div className="flex flex-col gap-1 rounded-md border bg-muted/30 p-3">
            <div className="flex items-start justify-between gap-2">
              <span className="text-sm">
                {result.transcript || '(nothing heard)'}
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

export default UrlAudio
