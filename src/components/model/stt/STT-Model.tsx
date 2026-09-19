"use client"

import { Cpu } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { cn } from '@/lib/utils'
import { ProviderSection } from './provider-section'
import { ApiKeySection } from './api-key-section'
import { ModelSection } from './model-section'
import { PromptSection } from './prompt-section'
import type { WhisperModelOption } from './options'
import { NO_DOWNLOAD_PROGRESS, NO_WHISPER_MODELS } from './options'

export function Model({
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
  className?: string
}) {
  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Cpu className="size-4 text-muted-foreground" />
          STT Provider & Model
        </CardTitle>
        <CardDescription>Speech to text models for local and cloud.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <ProviderSection
          whisperProvider={whisperProvider}
          onWhisperProviderChange={onWhisperProviderChange}
          whisperModel={whisperModel}
          onWhisperModelChange={onWhisperModelChange}
        />
        {whisperProvider !== 'local' && <ApiKeySection whisperProvider={whisperProvider} />}
        <ModelSection
          whisperProvider={whisperProvider}
          whisperModel={whisperModel}
          onWhisperModelChange={onWhisperModelChange}
          whisperModels={whisperModels}
          onDownloadModel={onDownloadModel}
          downloadProgress={downloadProgress}
          isDownloading={isDownloading}
        />
        <PromptSection initialPrompt={initialPrompt} onInitialPromptChange={onInitialPromptChange} />
      </CardContent>
    </Card>
  )
}

export default Model
