"use client"

import { useEffect, useState } from 'react'
import { Cpu, Globe, ChevronDown, Download } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Input } from '@/components/ui/input'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { ScrollArea } from '@/components/ui/scroll-area'
import { cn } from '@/lib/utils'

export type DtypeOption = 'f32' | 'f16' | 'bf16'

export type WhisperProviderOption = 'local' | 'groq' | 'openai' | 'openrouter'

export interface WhisperModelOption {
  value: string
  label: string
  params?: string
  size?: string
  hint?: string
  is_downloaded?: boolean
}

const WHISPER_MODEL_OPTIONS: { value: string; label: string; params: string; size: string; hint: string }[] = [
  { value: 'ggml-tiny.bin', label: 'tiny', params: '39M', size: '75MB', hint: 'fastest, lowest accuracy' },
  { value: 'ggml-tiny.en.bin', label: 'tiny.en', params: '39M', size: '75MB', hint: 'tiny English-only' },
  { value: 'ggml-base.bin', label: 'base', params: '74M', size: '147MB', hint: 'balanced multilingual' },
  { value: 'ggml-base.en.bin', label: 'base.en', params: '74M', size: '142MB', hint: 'balanced English-only' },
  { value: 'ggml-small.bin', label: 'small', params: '244M', size: '488MB', hint: 'better accuracy, ~3× base' },
  { value: 'ggml-small.en.bin', label: 'small.en', params: '244M', size: '466MB', hint: 'small English-only' },
  { value: 'ggml-medium.bin', label: 'medium', params: '769M', size: '1.5GB', hint: 'high accuracy, ~3× small' },
  { value: 'ggml-medium.en.bin', label: 'medium.en', params: '769M', size: '1.5GB', hint: 'medium English-only' },
  { value: 'ggml-distil-small.en.bin', label: 'distil-small.en', params: '244M', size: '300MB', hint: 'small accuracy at base speed' },
  { value: 'ggml-distil-medium.en.bin', label: 'distil-medium.en', params: '385M', size: '758MB', hint: 'medium accuracy at small speed' },
  { value: 'ggml-large-v3.bin', label: 'large-v3', params: '1550M', size: '2.9GB', hint: 'best multilingual, slow' },
  { value: 'ggml-large-v3-turbo.bin', label: 'large-v3-turbo', params: '809M', size: '1.6GB', hint: 'large accuracy at medium speed' },
]

const WHISPER_PROVIDER_OPTIONS: { value: WhisperProviderOption; label: string; hint: string }[] = [
  { value: 'local', label: 'Local', hint: 'offline, no data leaves device' },
  { value: 'groq', label: 'Groq', hint: 'cloud, fast' },
  { value: 'openai', label: 'OpenAI', hint: 'cloud, standard' },
  { value: 'openrouter', label: 'OpenRouter', hint: 'cloud, proxy' },
]

const PROVIDER_MODEL_OPTIONS: Record<WhisperProviderOption, { value: string; label: string }[]> = {
  local: WHISPER_MODEL_OPTIONS.map((o) => ({ value: o.value, label: `${o.label} (${o.params}, ${o.size})` })),
  groq: [
    { value: 'whisper-large-v3', label: 'whisper-large-v3' },
    { value: 'whisper-large-v3-turbo', label: 'whisper-large-v3-turbo' },
    { value: 'distil-whisper-large-v3-en', label: 'distil-whisper-large-v3-en' },
  ],
  openai: [{ value: 'whisper-1', label: 'whisper-1' }],
  openrouter: [
    { value: 'openai/whisper-large-v3', label: 'openai/whisper-large-v3' },
    { value: 'openai/whisper-1', label: 'openai/whisper-1' },
  ],
}

export function Model({
  initialPrompt,
  onInitialPromptChange,
  whisperProvider,
  onWhisperProviderChange,
  whisperModel,
  onWhisperModelChange,
  whisperModels = [],
  onDownloadModel,
  downloadProgress = {},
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
  const [apiKey, setApiKey] = useState('')
  const [apiKeyStatus, setApiKeyStatus] = useState<Record<string, boolean>>({})
  const [showKey, setShowKey] = useState(false)

  useEffect(() => {
    let cancelled = false
    ;(async () => {
      if (whisperProvider === 'local') return
      try {
        const { invoke } = await import('@tauri-apps/api/core')
        const hasKey = await invoke<boolean>('get_api_key_status', { provider: whisperProvider })
        if (!cancelled) setApiKeyStatus((prev) => ({ ...prev, [whisperProvider]: hasKey }))
      } catch {
        // not in Tauri
      }
    })()
    return () => {
      cancelled = true
    }
  }, [whisperProvider])

  const handleApiKeySave = async () => {
    try {
      const { invoke } = await import('@tauri-apps/api/core')
      await invoke('set_api_key', { provider: whisperProvider, key: apiKey })
      setApiKeyStatus((prev) => ({ ...prev, [whisperProvider]: apiKey.length > 0 }))
      setApiKey('')
    } catch (e) {
      console.error('set_api_key failed', e)
    }
  }

  const isLocal = whisperProvider === 'local'
  const providerModels = isLocal
    ? WHISPER_MODEL_OPTIONS
    : (PROVIDER_MODEL_OPTIONS[whisperProvider as WhisperProviderOption] as unknown as typeof WHISPER_MODEL_OPTIONS) ?? []
  const current =
    (providerModels as unknown as { value: string; label: string; params?: string; size?: string; hint?: string }[]).find(
      (o) => o.value === whisperModel,
    ) ??
    WHISPER_MODEL_OPTIONS.find((o) => o.value === whisperModel) ??
    WHISPER_MODEL_OPTIONS.find((o) => o.value === 'ggml-base.en.bin')!
  const modelInfo = whisperModels.find((m) => m.value === whisperModel) as WhisperModelOption | undefined
  const isDownloaded = isLocal ? (modelInfo?.is_downloaded ?? false) : true
  const progress = downloadProgress[whisperModel]
  const pct = progress && progress.total > 0 ? Math.round((progress.downloaded / progress.total) * 100) : null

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
        <div className="grid gap-2">
          <Label htmlFor="whisperProvider" className="flex items-center gap-2">
            <Globe className="size-4 text-muted-foreground" />
            Whisper provider
            <Badge variant={whisperProvider === 'local' ? 'secondary' : 'default'} className="text-xs">
              {whisperProvider === 'local' ? 'Offline' : 'Cloud'}
            </Badge>
          </Label>
          <DropdownMenu>
            <DropdownMenuTrigger
              id="whisperProvider"
              render={
                <Button variant="outline" className="w-full justify-between font-normal">
                  <span className="font-medium">
                    {WHISPER_PROVIDER_OPTIONS.find((o) => o.value === whisperProvider)?.label ?? whisperProvider}
                  </span>
                  <ChevronDown className="size-4 shrink-0 opacity-50" />
                </Button>
              }
            />
            <DropdownMenuContent align="start" className="w-[--anchor-width]">
              <DropdownMenuGroup>
                <DropdownMenuLabel>Whisper provider</DropdownMenuLabel>
              </DropdownMenuGroup>
              <DropdownMenuSeparator />
              <DropdownMenuRadioGroup
                value={whisperProvider}
                onValueChange={(v) => {
                  if (v) {
                    const provider = v as WhisperProviderOption
                    onWhisperProviderChange?.(provider)
                    const opts = PROVIDER_MODEL_OPTIONS[provider]
                    if (opts && opts.length > 0) {
                      const currentStillValid = opts.some((o) => o.value === whisperModel)
                      if (!currentStillValid) onWhisperModelChange?.(opts[0].value)
                    }
                  }
                }}
              >
                {WHISPER_PROVIDER_OPTIONS.map((opt) => (
                  <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
                    <div className="flex flex-col items-start">
                      <span className="font-medium">{opt.label}</span>
                      <span className="text-xs text-muted-foreground">{opt.hint}</span>
                    </div>
                  </DropdownMenuRadioItem>
                ))}
              </DropdownMenuRadioGroup>
            </DropdownMenuContent>
          </DropdownMenu>
          <p className="text-xs text-muted-foreground">
            <code className="font-mono">local</code> = offline <code>whisper-cli --device 0</code> (no data leaves device). Cloud = audio
            sent to provider.
          </p>
        </div>

        {whisperProvider !== 'local' && (
          <div className="grid gap-2 rounded-lg border p-3">
            <Label htmlFor="apiKey" className="flex items-center gap-2">
              API key for {WHISPER_PROVIDER_OPTIONS.find((o) => o.value === whisperProvider)?.label}
              <Badge variant={apiKeyStatus[whisperProvider] ? 'secondary' : 'outline'} className="text-xs">
                {apiKeyStatus[whisperProvider] ? '✓ Saved' : 'Not set'}
              </Badge>
            </Label>
            <div className="flex items-center gap-2">
              <Input
                id="apiKey"
                type={showKey ? 'text' : 'password'}
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                placeholder={apiKeyStatus[whisperProvider] ? '•••••••• (saved, enter new to overwrite)' : 'sk-... / gsk_...'}
                className="flex-1 font-mono text-sm"
              />
              <Button type="button" variant="outline" size="sm" onClick={() => setShowKey((v) => !v)}>
                {showKey ? 'Hide' : 'Show'}
              </Button>
            </div>
            <div className="flex items-center gap-2">
              <Button type="button" variant="outline" size="sm" onClick={handleApiKeySave} disabled={!apiKey.trim()}>
                Save key
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={async () => {
                  const { invoke } = await import('@tauri-apps/api/core')
                  await invoke('set_api_key', { provider: whisperProvider, key: '' })
                  setApiKey('')
                  setApiKeyStatus((prev) => ({ ...prev, [whisperProvider]: false }))
                }}
              >
                Delete
              </Button>
            </div>
            <p className="text-xs text-muted-foreground">Stored in OS keychain (Windows Credential Manager) — never in settings.json.</p>
          </div>
        )}

        <div className="grid gap-2">
          <Label htmlFor="whisperModel" className="flex items-center gap-2">
            <Cpu className="size-4 text-muted-foreground" />
            Whisper model
            <Badge variant="outline" className="text-xs">
              {isLocal ? (isDownloaded ? '✓ Downloaded' : '↓ Download needed') : 'Cloud — no download'}
            </Badge>
          </Label>
          {(() => {
            return (
              <>
                <DropdownMenu>
                  <DropdownMenuTrigger
                    id="whisperModel"
                    render={
                      <Button variant="outline" className="w-full justify-between font-normal">
                        <span className="flex items-center gap-2">
                          <span className="font-medium">{(current as unknown as { label: string }).label}</span>
                          {isLocal && (current as unknown as { params?: string }).params && (
                            <span className="text-xs text-muted-foreground">
                              {(current as unknown as { params: string; size: string }).params},{' '}
                              {(current as unknown as { params: string; size: string }).size}
                            </span>
                          )}
                        </span>
                        <ChevronDown className="size-4 shrink-0 opacity-50" />
                      </Button>
                    }
                  />
                  <DropdownMenuContent align="start" className="w-[--anchor-width] overflow-y-hidden p-0">
                    <div className="p-1 pb-0">
                      <DropdownMenuGroup>
                        <DropdownMenuLabel>{isLocal ? 'Whisper model (download to use)' : `Model for ${whisperProvider}`}</DropdownMenuLabel>
                      </DropdownMenuGroup>
                      <DropdownMenuSeparator />
                    </div>
                    <ScrollArea className={isLocal ? 'h-80' : 'max-h-80'}>
                      <div className="p-1">
                        <DropdownMenuRadioGroup
                          value={whisperModel}
                          onValueChange={(v) => {
                            if (v) onWhisperModelChange?.(v)
                          }}
                        >
                          {(isLocal
                            ? WHISPER_MODEL_OPTIONS
                            : (PROVIDER_MODEL_OPTIONS[whisperProvider as WhisperProviderOption] as unknown as typeof WHISPER_MODEL_OPTIONS)
                          ).map((opt) => {
                            const info = isLocal ? whisperModels.find((m) => m.value === opt.value) : null
                            const downloaded = isLocal ? (info?.is_downloaded ?? false) : true
                            return (
                              <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
                                <div className="flex flex-col items-start">
                                  <span className="flex items-center gap-1.5 font-medium">
                                    {opt.label}
                                    {isLocal && (
                                      <span className="text-xs font-normal text-muted-foreground">
                                        ({opt.params}, {opt.size})
                                      </span>
                                    )}
                                    {downloaded ? (
                                      <Badge variant="secondary" className="ml-1 px-1 py-0 text-[10px]">
                                        ✓
                                      </Badge>
                                    ) : (
                                      <Badge variant="outline" className="ml-1 px-1 py-0 text-[10px]">
                                        ↓
                                      </Badge>
                                    )}
                                  </span>
                                  <span className="text-xs text-muted-foreground">{(opt as unknown as { hint?: string }).hint ?? ''}</span>
                                </div>
                              </DropdownMenuRadioItem>
                            )
                          })}
                        </DropdownMenuRadioGroup>
                      </div>
                    </ScrollArea>
                  </DropdownMenuContent>
                </DropdownMenu>
                {!isDownloaded && (
                  <div className="flex items-center gap-2">
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={isDownloading === whisperModel}
                      onClick={() => onDownloadModel?.(whisperModel)}
                      className="gap-1.5"
                    >
                      <Download className="size-3.5" />
                      {isDownloading === whisperModel ? 'Downloading…' : `Download ${(current as unknown as { label: string }).label}`}
                    </Button>
                    <span className="text-xs text-muted-foreground">
                      Not yet downloaded — {(current as unknown as { size?: string }).size ?? '??'} download on click
                    </span>
                  </div>
                )}
                {pct !== null && isDownloading === whisperModel && (
                  <div className="flex items-center gap-2">
                    <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted">
                      <div className="h-full bg-primary transition-all" style={{ width: `${pct}%` }} />
                    </div>
                    <span className="text-xs tabular-nums text-muted-foreground">{pct}%</span>
                  </div>
                )}
                <p className="text-xs text-muted-foreground">
                  Pick any model that fits your machine — next dictation uses it. Large models need 1.5-3GB download and are slower on Vega 8.
                </p>
              </>
            )
          })()}
        </div>

        <div className="grid gap-2">
          <Label htmlFor="initialPrompt">
            Whisper initial prompt <Badge variant="outline" className="text-xs">domain hint</Badge>
          </Label>
          <Input
            id="initialPrompt"
            type="text"
            value={initialPrompt}
            onChange={(e) => onInitialPromptChange?.(e.target.value)}
            placeholder="The user is dictating in English. Transcribe clearly with proper punctuation."
            className="font-mono text-sm"
          />
          <p className="text-xs text-muted-foreground">Optional hint for whisper — e.g. knife sharpening, kitchen tools. Empty = no prompt.</p>
        </div>
      </CardContent>
    </Card>
  )
}

export default Model
