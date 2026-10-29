"use client"

import { useEffect, useState } from 'react'
import { Cpu } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { cn } from '@/lib/utils'
import { ProviderSection } from './provider-section'
import { ApiKeySection } from './api-key-section'
import { ModelSection } from './model-section'
import { InfoTip } from '@/components/shared/info-tip'
import { OptionDropdown } from '@/components/model/shared/option-dropdown'
import { PromptSection } from './prompt-section'
import type { WhisperModelOption } from './options'
import { COMPUTE_OPTIONS, NO_DOWNLOAD_PROGRESS, NO_WHISPER_MODELS } from './options'
import { FEATURES } from '@/config/features'
import { diarizationModelStatus, downloadDiarizationModel, isTauri } from '@/lib/tauri'

function Model({
  initialPrompt,
  onInitialPromptChange,
  whisperProvider,
  onWhisperProviderChange,
  whisperModel,
  onWhisperModelChange,
  whisperModels = NO_WHISPER_MODELS,
  onDownloadModel,
  downloadProgress = NO_DOWNLOAD_PROGRESS,
  isDownloading = null,
  compute,
  onComputeChange,
  gpuVerified,
  className,
}: {
  initialPrompt: string
  onInitialPromptChange?: (s: string) => void
  whisperProvider: string
  onWhisperProviderChange?: (p: string) => void
  whisperModel: string
  onWhisperModelChange?: (m: string) => void
  whisperModels?: WhisperModelOption[]
  onDownloadModel?: (file: string) => void
  downloadProgress?: Record<string, { downloaded: number; total: number }>
  isDownloading?: string | null
  compute: string
  onComputeChange?: (c: string) => void
  gpuVerified?: boolean | null
  className?: string
}) {
  // Local-only mode: the provider picker is hidden and everything downstream
  // sees `local`. Flip FEATURES.localOnlyTranscription to restore providers.
  const effectiveProvider = FEATURES.localOnlyTranscription ? 'local' : whisperProvider
  const [diarDownload, setDiarDownload] = useState<'idle' | 'busy' | 'done' | 'error'>('idle')
  const [diarError, setDiarError] = useState<string | null>(null)
  // Reflect weights already on disk (downloaded in a previous session) so
  // the section doesn't prompt for a download every restart.
  const [diarReady, setDiarReady] = useState(false)

  useEffect(() => {
    let cancelled = false
    void diarizationModelStatus()
      .then((ready) => {
        if (!cancelled) setDiarReady(ready)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])

  const handleDiarDownload = async () => {
    if (diarDownload === 'busy') return
    setDiarDownload('busy')
    setDiarError(null)
    try {
      await downloadDiarizationModel()
      setDiarDownload('done')
      setDiarReady(true)
    } catch (e: unknown) {
      setDiarDownload('error')
      setDiarError(e instanceof Error ? e.message : String(e))
    }
  }
  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Cpu className="size-4 text-muted-foreground" />
          STT Model
        </CardTitle>
        <CardDescription>Speech-to-text models for local and cloud.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        {!FEATURES.localOnlyTranscription && (
          <ProviderSection
            whisperProvider={whisperProvider}
            onWhisperProviderChange={onWhisperProviderChange}
            whisperModel={whisperModel}
            onWhisperModelChange={onWhisperModelChange}
          />
        )}
        {effectiveProvider !== 'local' && (
          <ApiKeySection key={effectiveProvider} whisperProvider={effectiveProvider} />
        )}
        <ModelSection
          whisperProvider={effectiveProvider}
          whisperModel={whisperModel}
          onWhisperModelChange={onWhisperModelChange}
          whisperModels={whisperModels}
          onDownloadModel={onDownloadModel}
          downloadProgress={downloadProgress}
          isDownloading={isDownloading}
        />
        {effectiveProvider === 'local' && (
          <div className="grid gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <Label htmlFor="compute" className="flex items-center gap-2">
                <Cpu className="size-4 text-muted-foreground" />
                Compute
                {compute === 'gpu' && gpuVerified === false && (
                  <Badge variant="destructive" className="text-xs">
                    Self-test failed — expect wrong transcripts
                  </Badge>
                )}
                {compute === 'gpu' && gpuVerified === true && (
                  <Badge variant="secondary" className="text-xs">
                    Self-test passed
                  </Badge>
                )}
              </Label>
              <InfoTip
                label="Compute"
                description="Auto follows the GPU self-test. Forcing GPU skips that safety check."
              />
            </div>
            <OptionDropdown
              id="compute"
              menuLabel="Compute device"
              value={compute}
              options={COMPUTE_OPTIONS}
              onChange={(v) => onComputeChange?.(v)}
            />
          </div>
        )}
        <PromptSection initialPrompt={initialPrompt} onInitialPromptChange={onInitialPromptChange} />
        <div className="flex items-center justify-between gap-4 rounded-lg border p-3">
          <div className="flex flex-col gap-1">
            <div className="flex min-w-0 items-center gap-2">
              <div className="text-sm font-medium">Speaker labels</div>
              <InfoTip
                label="Speaker labels"
                description="Diarization weights for labeling workspace transcripts with Speaker 1, Speaker 2, and so on (up to 8). Fully on-device; each workspace tab has its own labels switch. Local transcription only."
              />
            </div>
            <div className="flex flex-wrap items-center gap-2 pt-1">
              {diarReady && diarDownload === 'idle' ? (
                <span className="text-xs font-medium text-muted-foreground">
                  ✓ Downloaded
                </span>
              ) : (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={diarDownload === 'busy' || !isTauri()}
                  onClick={() => void handleDiarDownload()}
                >
                  {diarDownload === 'busy' ? 'Downloading…' : 'Download diarization model (107 MB)'}
                </Button>
              )}
              {diarDownload === 'done' && (
                <span className="text-xs text-muted-foreground">Ready</span>
              )}
              {diarDownload === 'error' && diarError && (
                <span className="text-xs text-destructive">{diarError}</span>
              )}
            </div>
          </div>
        </div>
      </CardContent>
    </Card>
  )
}

export default Model
