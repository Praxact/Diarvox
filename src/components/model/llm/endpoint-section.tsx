'use client'

import { Server } from 'lucide-react'
import { InfoTip } from '@/components/model/shared/info-tip'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import type { LlmProviderOption } from '@/lib/tauri'
import { isAzureProvider } from './options'

export function EndpointSection({
  provider,
  baseUrl,
  onBaseUrlChange,
}: {
  provider: LlmProviderOption
  baseUrl: string
  onBaseUrlChange?: (baseUrl: string) => void
}) {
  const azure = isAzureProvider(provider)
  const hint = azure
    ? 'Use the resource endpoint only. The model field is the deployment name; do not include /openai/deployments.'
    : 'OpenAI-compatible base URL ending in /v1. Loopback hosts may use http; remote hosts require https.'

  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor="llmBaseUrl" className="flex items-center gap-2">
          <Server className="size-4 text-muted-foreground" />
          {azure ? 'Azure resource endpoint' : 'Local endpoint'}
        </Label>
        <InfoTip
          label={azure ? 'Azure resource endpoint' : 'Local endpoint'}
          description={hint}
        />
      </div>
      <Input
        id="llmBaseUrl"
        type="url"
        value={baseUrl}
        onChange={(event) => onBaseUrlChange?.(event.target.value)}
        placeholder={
          azure ? 'https://your-resource.openai.azure.com' : 'http://localhost:11434/v1'
        }
        autoComplete="off"
        spellCheck={false}
        aria-describedby="llmBaseUrl-hint"
        className="font-mono text-sm"
      />
      <p id="llmBaseUrl-hint" className="sr-only">
        {hint}
      </p>
    </div>
  )
}
