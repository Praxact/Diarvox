"use client"

import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { TriangleAlert } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import Model from '@/components/model/stt/STT-Model'
import SpeakerLabelsCard from '@/components/model/stt/speaker-labels-card'
import LLM from '@/components/model/llm/LLM-Model'
import type { ModelCapability } from '@/components/model/stt/options'
import { deleteWhisperModel, getHealth, type DictationSettings } from '@/lib/tauri'

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

/** Shape returned by the `list_whisper_models` command. The capability fields
 *  are optional so an older daemon build (or a partial payload) still parses. */
interface WhisperModelRow {
  file: string
  label: string
  params: string
  size_mb: number
  hint: string
  is_downloaded: boolean
  is_bundled?: boolean
  can_delete?: boolean
  required_memory_mb?: number | null
  requirements_are_measured?: boolean
  capability?: ModelCapability
  capability_hint?: string | null
  available_memory_mb?: number
}

export default function ModelsPage({
  settings,
  onUpdate,
}: {
  settings: DictationSettings
  onUpdate: <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => void
}) {
  const [whisperModels, setWhisperModels] = useState<WhisperModelRow[]>([])
  const [downloadProgress, setDownloadProgress] = useState<Record<string, { downloaded: number; total: number }>>({})
  const [isDownloading, setIsDownloading] = useState<string | null>(null)
  const [downloadError, setDownloadError] = useState<{ file: string; message: string } | null>(null)
  const [gpuVerified, setGpuVerified] = useState<boolean | null>(null)

  useEffect(() => {
    let cancelled = false
    getHealth()
      .then((health) => {
        if (!cancelled) setGpuVerified(health?.gpu_verified ?? null)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])

  useEffect(() => {
    let cancelled = false
    ;(async () => {
      try {
        const models = await invoke<WhisperModelRow[]>('list_whisper_models')
        if (!cancelled) setWhisperModels(models)
      } catch {
        // not in Tauri — keep empty, Model will fall back to static list
      }
    })()
    return () => {
      cancelled = true
    }
  }, [])

  useEffect(() => {
    let unlisten: (() => void) | undefined
    ;(async () => {
      try {
        unlisten = await listen<{ file: string; downloaded: number; total: number }>(
          'whisper:download-progress',
          (e) => {
            const { file, downloaded, total } = e.payload
            setDownloadProgress((prev) => ({ ...prev, [file]: { downloaded, total } }))
          },
        )
      } catch {
        // not in Tauri (browser dev) — no download progress to listen to
      }
    })()
    return () => unlisten?.()
  }, [])

  const handleDownload = async (file: string) => {
    setDownloadError(null)
    setIsDownloading(file)
    setDownloadProgress((prev) => ({ ...prev, [file]: { downloaded: 0, total: 0 } }))
    try {
      await invoke('download_whisper_model', { file })
    } catch (e) {
      console.error('download failed', e)
      setDownloadError({ file, message: errorMessage(e) })
      setIsDownloading(null)
      return
    }

    // The command resolves after the temp file is renamed into place. Reflect
    // that immediately, then refresh capabilities. A failed refresh must not
    // undo a download that already succeeded.
    setWhisperModels((prev) =>
      prev.map((model) =>
        model.file === file ? { ...model, is_downloaded: true, can_delete: true } : model,
      ),
    )
    setIsDownloading(null)

    try {
      setWhisperModels(await invoke<WhisperModelRow[]>('list_whisper_models'))
    } catch {
      // Keep the optimistic downloaded row; the download itself succeeded.
    }
  }

  const handleDeleteModel = async (file: string) => {
    setDownloadError(null)
    await deleteWhisperModel(file)
    // Deletion succeeded. Reflect it even if refreshing the catalog fails: a
    // bundled copy remains readable, a downloaded-only model is now absent.
    const updated = whisperModels.map((model) =>
      model.file === file
        ? { ...model, is_downloaded: model.is_bundled ?? false, can_delete: false }
        : model,
    )
    setWhisperModels(updated)

    const models = await invoke<WhisperModelRow[]>('list_whisper_models').catch(() => updated)
    setWhisperModels(models)

    if (settings.whisperModel !== file) return
    const deleted = models.find((model) => model.file === file)
    if (deleted?.is_downloaded) return

    const candidates = models.filter((model) => model.file !== file && model.is_downloaded)
    const fallback =
      candidates.find((model) => model.file === 'ggml-base.bin') ?? candidates[0]
    if (fallback) onUpdate('whisperModel', fallback.file)
  }

  // Map daemon WhisperModelInfo (file/size_mb) to Model's expected shape (value/size)
  const modelOptions = whisperModels.length
    ? whisperModels.map((m) => ({
        value: m.file,
        label: m.label,
        params: m.params,
        size: `${m.size_mb}MB`,
        hint: m.hint,
        is_downloaded: m.is_downloaded,
        is_bundled: m.is_bundled ?? false,
        can_delete: m.can_delete ?? false,
        required_memory_mb: m.required_memory_mb ?? null,
        requirements_are_measured: m.requirements_are_measured ?? false,
        capability: m.capability ?? 'ok',
        capability_hint: m.capability_hint ?? null,
        available_memory_mb: m.available_memory_mb ?? 0,
      }))
    : undefined

  return (
    <div className="bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        {downloadError && (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertTitle>Couldn&apos;t download {downloadError.file}</AlertTitle>
            <AlertDescription>{downloadError.message}</AlertDescription>
          </Alert>
        )}
        <Model
          initialPrompt={settings.initialPrompt}
          onInitialPromptChange={(s) => onUpdate('initialPrompt', s)}
          whisperProvider={settings.whisperProvider}
          onWhisperProviderChange={(p) => onUpdate('whisperProvider', p as unknown as DictationSettings['whisperProvider'])}
          whisperModel={settings.whisperModel}
          onWhisperModelChange={(m) => onUpdate('whisperModel', m)}
          whisperModels={modelOptions}
          onDownloadModel={handleDownload}
          onDeleteModel={handleDeleteModel}
          downloadProgress={downloadProgress}
          isDownloading={isDownloading}
          compute={settings.compute}
          onComputeChange={(c) => onUpdate('compute', c as unknown as DictationSettings['compute'])}
          gpuVerified={gpuVerified}
        />
        <SpeakerLabelsCard />
        <LLM
          key={settings.llmProvider}
          enabled={settings.llmCleanupEnabled}
          onEnabledChange={(value) => onUpdate('llmCleanupEnabled', value)}
          provider={settings.llmProvider}
          onProviderChange={(value) => onUpdate('llmProvider', value)}
          model={settings.llmModel}
          onModelChange={(value) => onUpdate('llmModel', value)}
          baseUrl={settings.llmBaseUrl}
          onBaseUrlChange={(value) => onUpdate('llmBaseUrl', value)}
          prompt={settings.llmPrompt}
          onPromptChange={(value) => onUpdate('llmPrompt', value)}
          maxTokens={settings.llmMaxTokens}
          onMaxTokensChange={(value) => onUpdate('llmMaxTokens', value)}
          temperature={settings.llmTemperature}
          onTemperatureChange={(value) => onUpdate('llmTemperature', value)}
        />
      </div>
    </div>
  )
}