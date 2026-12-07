'use client'

import { Sparkles } from 'lucide-react'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { cn } from '@/lib/utils'
import type { LlmProviderOption } from '@/lib/tauri'
import { ProviderKeySection } from '../shared/provider-key/provider-key-section'
import { LlmCleanupToggle } from './cleanup-toggle'
import { EndpointSection } from './endpoint-section'
import { GenerationSection } from './generation-section'
import { ModelSection } from './model-section'
import { PromptSection } from './prompt-section'
import { ProviderSection } from './provider-section'
import { isAzureProvider, isLocalProvider } from './options'
import { useLlmKeySection } from './use-llm-key-section'
import { useLlmModelCatalog } from './use-llm-model-catalog'
import { buildLlmWarnings } from './build-warnings'
import { LlmWarnings } from './warnings'

function LLM({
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
  className?: string
}) {
  const modelOptions = useLlmModelCatalog(provider)
  const local = isLocalProvider(provider)
  const endpoint = local || isAzureProvider(provider)
  const keySection = useLlmKeySection({
    provider,
    model,
    baseUrl,
    prompt,
    maxTokens,
    temperature,
  })
  const warnings = buildLlmWarnings({
    enabled,
    provider,
    model,
    baseUrl,
    prompt,
    maxTokens,
    temperature,
    endpoint,
    local,
    keyStatus: keySection.status,
    keyError: keySection.statusError,
  })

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
        <LlmWarnings warnings={warnings} />

        <LlmCleanupToggle
          enabled={enabled}
          onEnabledChange={onEnabledChange}
        />

        {enabled && (
          <>
            <ProviderSection
              provider={provider}
              onProviderChange={(next) => {
                if (next !== provider) onModelChange?.('')
                onProviderChange?.(next)
              }}
            />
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
            {!local && <ProviderKeySection section={keySection} />}
            <GenerationSection
              maxTokens={maxTokens}
              onMaxTokensChange={onMaxTokensChange}
              temperature={temperature}
              onTemperatureChange={onTemperatureChange}
            />
            <PromptSection prompt={prompt} onPromptChange={onPromptChange} />
          </>
        )}
      </CardContent>
    </Card>
  )
}

export default LLM
