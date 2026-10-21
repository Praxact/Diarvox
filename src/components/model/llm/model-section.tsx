'use client'

import { Cpu } from 'lucide-react'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import type { LlmProviderOption } from '@/lib/tauri'
import { providerLabel } from './options'

export function ModelSection({
  provider,
  model,
  onModelChange,
}: {
  provider: LlmProviderOption
  model: string
  onModelChange?: (model: string) => void
}) {
  return (
    <div className="grid gap-2">
      <Label htmlFor="llmModel" className="flex items-center gap-2">
        <Cpu className="size-4 text-muted-foreground" />
        Cleanup model
      </Label>
      <Input
        id="llmModel"
        type="text"
        value={model}
        onChange={(event) => onModelChange?.(event.target.value)}
        placeholder="model-id"
        autoComplete="off"
        spellCheck={false}
        aria-describedby="llmModel-hint"
        className="font-mono text-sm"
      />
      <p id="llmModel-hint" className="text-xs text-muted-foreground">
        Exact model ID for {providerLabel(provider)}. Any ID the provider accepts works.
      </p>
    </div>
  )
}
