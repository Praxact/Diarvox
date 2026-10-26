'use client'

import { Cpu } from 'lucide-react'
import { InfoTip } from '@/components/model/shared/info-tip'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import type { LlmModelOption, LlmProviderOption } from '@/lib/tauri'
import { isAzureProvider, providerLabel } from './options'

export function ModelSection({
  provider,
  model,
  models = [],
  onModelChange,
}: {
  provider: LlmProviderOption
  model: string
  models?: LlmModelOption[]
  onModelChange?: (model: string) => void
}) {
  const azure = isAzureProvider(provider)
  const hint = azure
    ? 'Enter the Azure deployment name you configured. Catalog suggestions are model names.'
    : models.length > 0
      ? `Search ${models.length} catalog models or enter any ID ${providerLabel(provider)} accepts.`
      : `Exact model ID for ${providerLabel(provider)}. Any ID the provider accepts works.`

  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor="llmModel" className="flex items-center gap-2">
          <Cpu className="size-4 text-muted-foreground" />
          Cleanup model
        </Label>
        <InfoTip label="Cleanup model" description={hint} />
      </div>
      <Input
        id="llmModel"
        type="text"
        value={model}
        onChange={(event) => onModelChange?.(event.target.value)}
        placeholder="model-id"
        autoComplete="off"
        spellCheck={false}
        list="llmModel-options"
        aria-describedby="llmModel-hint"
        className="font-mono text-sm"
      />
      <datalist id="llmModel-options">
        {models.map((option) => (
          <option key={option.id} value={option.id}>
            {option.label}
          </option>
        ))}
      </datalist>
      <p id="llmModel-hint" className="sr-only">
        {hint}
      </p>
    </div>
  )
}
