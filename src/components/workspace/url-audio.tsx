"use client"

import { useState } from 'react'
import { Link2 } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { cn } from '@/lib/utils'
import {
  transcribeAudioUrl,
  type FileTranscriptionResult,
} from '@/lib/tauri'
import { TranscriptionResultCard } from './transcription-result'

export function UrlAudio({ className }: { className?: string }) {
  const [url, setUrl] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [result, setResult] = useState<FileTranscriptionResult | null>(null)
  const [isImporting, setIsImporting] = useState(false)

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
    setIsImporting(true)
    try {
      setResult(await transcribeAudioUrl(trimmed))
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setIsImporting(false)
    }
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

        {result && <TranscriptionResultCard result={result} />}
      </CardContent>
    </Card>
  )
}

export default UrlAudio
