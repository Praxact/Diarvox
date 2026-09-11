"use client"

import { useEffect, useState } from 'react'
import Model from '@/components/model/STT-Model'
import type { DictationSettings } from '@/lib/tauri'

export default function ModelsPage({
  settings,
  onUpdate,
}: {
  settings: DictationSettings
  onUpdate: <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => void
}) {
  const [whisperModels, setWhisperModels] = useState<
    { file: string; label: string; params: string; size_mb: number; hint: string; is_downloaded: boolean }[]
  >([])
  const [downloadProgress, setDownloadProgress] = useState<Record<string, { downloaded: number; total: number }>>({})
  const [isDownloading, setIsDownloading] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    ;(async () => {
      try {
        const { invoke } = await import('@tauri-apps/api/core')
        const models = await invoke<
          { file: string; label: string; params: string; size_mb: number; hint: string; is_downloaded: boolean }[]
        >('list_whisper_models')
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
        const { listen } = await import('@tauri-apps/api/event')
        unlisten = await listen<{ file: string; downloaded: number; total: number }>(
          'whisper:download-progress',
          (e) => {
            const { file, downloaded, total } = e.payload
            setDownloadProgress((prev) => ({ ...prev, [file]: { downloaded, total } }))
            if (total > 0 && downloaded >= total) {
              setIsDownloading(null)
              import('@tauri-apps/api/core').then(({ invoke }) =>
                invoke<
                  { file: string; label: string; params: string; size_mb: number; hint: string; is_downloaded: boolean }[]
                >('list_whisper_models')
                  .then(setWhisperModels)
                  .catch(() => {}),
              )
            }
          },
        )
      } catch {
        // not in Tauri (browser dev) — no download progress to listen to
      }
    })()
    return () => unlisten?.()
  }, [])

  const handleDownload = async (file: string) => {
    setIsDownloading(file)
    try {
      const { invoke } = await import('@tauri-apps/api/core')
      await invoke('download_whisper_model', { file })
    } catch (e) {
      console.error('download failed', e)
      setIsDownloading(null)
    }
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
      }))
    : undefined

  return (
    <div className="min-h-svh bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        <Model
          initialPrompt={settings.initialPrompt}
          onInitialPromptChange={(s) => onUpdate('initialPrompt', s)}
          whisperProvider={settings.whisperProvider}
          onWhisperProviderChange={(p) => onUpdate('whisperProvider', p as unknown as DictationSettings['whisperProvider'])}
          whisperModel={settings.whisperModel}
          onWhisperModelChange={(m) => onUpdate('whisperModel', m)}
          whisperModels={modelOptions}
          onDownloadModel={handleDownload}
          downloadProgress={downloadProgress}
          isDownloading={isDownloading}
        />
      </div>
    </div>
  )
}