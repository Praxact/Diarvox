'use client'

import { useCallback, useEffect, useState } from 'react'
import { ShieldCheck, Sparkles, TriangleAlert } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { useTauriSubscription } from '@/hooks/use-tauri-subscription'
import { cn } from '@/lib/utils'
import {
  isTauri,
  listenProviderKeyChanged,
  listLlmModels,
  type LlmModelOption,
  type LlmProviderOption,
} from '@/lib/tauri'
import { ApiKeySection } from './api-key-section'
import { EndpointSection } from './endpoint-section'
import { GenerationSection } from './generation-section'
import { ModelSection } from './model-section'
import { PromptSection } from './prompt-section'
import { ProviderSection } from './provider-section'
import {
  isAzureProvider,
  isLocalProvider,
  providerLabel,
  validateLlmMaxTokens,
  validateLlmPrompt,
  validateLlmTemperature,
  validateModelId,
  validateProviderBaseUrl,
  type LlmKeyStatus,
} from './options'

export function LLM({
  enabled,
  onEnabledChange,
  provider,
  onProviderChange,
  model,
  onModelChange,
  baseUrl,
  onBaseUrlChange,
  prompt,
  onPromptChange,
  maxTokens,
  onMaxTokensChange,
  temperature,
  onTemperatureChange,
  sttProvider,
  className,
}: {
  enabled: boolean
  onEnabledChange?: (enabled: boolean) => void
  provider: LlmProviderOption
  onProviderChange?: (provider: LlmProviderOption) => void
  model: string
  onModelChange?: (model: string) => void
  baseUrl: string
  onBaseUrlChange?: (baseUrl: string) => void
  prompt: string
  onPromptChange?: (prompt: string) => void
  maxTokens: number
  onMaxTokensChange?: (maxTokens: number) => void
  temperature: number
  onTemperatureChange?: (temperature: number) => void
  sttProvider: string
  className?: string
}) {
  const [keyStatus, setKeyStatus] = useState<Record<string, LlmKeyStatus>>({})
  const [modelCatalog, setModelCatalog] = useState<{
    provider: LlmProviderOption
    models: LlmModelOption[]
  }>({ provider: '', models: [] })
  const handleKeyStatusChange = useCallback(
    (changedProvider: LlmProviderOption, status: LlmKeyStatus) => {
      setKeyStatus((previous) => ({ ...previous, [changedProvider]: status }))
    },
    [],
  )

  useTauriSubscription((isCancelled) =>
    listenProviderKeyChanged(({ provider: changedProvider, hasKey }) => {
      if (isCancelled()) return
      handleKeyStatusChange(changedProvider, hasKey ? 'saved' : 'missing')
    }),
  )

  useEffect(() => {
    if (!isTauri()) return

    let cancelled = false
    void listLlmModels(provider)
      .then((models) => {
        if (!cancelled) setModelCatalog({ provider, models })
      })
      .catch(() => {
        if (!cancelled) setModelCatalog({ provider, models: [] })
      })
    return () => {
      cancelled = true
    }
  }, [provider])

  const modelOptions = modelCatalog.provider === provider ? modelCatalog.models : []
  const local = isLocalProvider(provider)
  const endpoint = local || isAzureProvider(provider)
  const warnings: string[] = []
  if (enabled) {
    const modelError = validateModelId(model)
    if (modelError) warnings.push(modelError)
    const promptError = validateLlmPrompt(prompt)
    if (promptError) warnings.push(promptError)
    const maxTokensError = validateLlmMaxTokens(maxTokens)
    if (maxTokensError) warnings.push(maxTokensError)
    const temperatureError = validateLlmTemperature(temperature)
    if (temperatureError) warnings.push(temperatureError)
    if (endpoint) {
      const urlError = validateProviderBaseUrl(provider, baseUrl)
      if (urlError) warnings.push(urlError)
    }
    if (!local && keyStatus[provider] === 'missing') {
      warnings.push(`Add an API key for ${providerLabel(provider)}.`)
    }
  }

  const sttLocal = sttProvider === 'local'
  const privacyTitle = local ? 'Local cleanup endpoint' : 'Transcript text leaves this device'
  const privacyDescription = local
    ? `Cleanup sends transcript text to the endpoint you configure. ${
        sttLocal
          ? 'Audio stays on this device.'
          : 'Audio is sent to your cloud STT provider for transcription.'
      }`
    : `Cleanup sends transcript text to ${providerLabel(provider)}. ${
        sttLocal
          ? 'Audio stays local; only text is sent for cleanup.'
          : 'Audio is sent to your cloud STT provider for transcription.'
      }`

  return (
    <Card className={cn(className)}>
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-2 text-base">
          <Sparkles className="size-4 text-muted-foreground" />
          LLM Cleanup
        </CardTitle>
        <CardDescription>
          Optional post-processing after transcription. Failures fall back to the raw transcript.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <div className="flex items-center justify-between gap-4 rounded-lg border p-4">
          <div className="min-w-0">
            <Label htmlFor="llmCleanupEnabled" className="mb-1">
              Clean up transcripts
            </Label>
            <p className="text-xs text-muted-foreground">
              Removes fillers and fixes punctuation with the selected provider. Off by default.
            </p>
          </div>
          <Switch
            id="llmCleanupEnabled"
            checked={enabled}
            onCheckedChange={(value) => onEnabledChange?.(Boolean(value))}
            aria-label="Enable LLM cleanup"
          />
        </div>

        <ProviderSection provider={provider} onProviderChange={onProviderChange} />
        {endpoint && (
          <EndpointSection
            provider={provider}
            baseUrl={baseUrl}
            onBaseUrlChange={onBaseUrlChange}
          />
        )}
        <ModelSection
          provider={provider}
          model={model}
          models={modelOptions}
          onModelChange={onModelChange}
        />
        {!local && (
          <ApiKeySection
            key={provider}
            provider={provider}
            status={keyStatus[provider] ?? 'checking'}
            onStatusChange={handleKeyStatusChange}
          />
        )}
        <PromptSection prompt={prompt} onPromptChange={onPromptChange} />
        <GenerationSection
          maxTokens={maxTokens}
          onMaxTokensChange={onMaxTokensChange}
          temperature={temperature}
          onTemperatureChange={onTemperatureChange}
        />

        {warnings.length > 0 && (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertTitle>Check the cleanup settings</AlertTitle>
            <AlertDescription>
              <ul className="list-disc pl-4">
                {warnings.map((warning) => (
                  <li key={warning}>{warning}</li>
                ))}
              </ul>
            </AlertDescription>
          </Alert>
        )}

        <Alert role="note">
          {local ? <ShieldCheck /> : <TriangleAlert />}
          <AlertTitle>{privacyTitle}</AlertTitle>
          <AlertDescription>{privacyDescription}</AlertDescription>
        </Alert>
      </CardContent>
    </Card>
  )
}

export default LLM
