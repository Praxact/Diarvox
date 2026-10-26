'use client'

import { Globe } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { InfoTip } from '@/components/model/shared/info-tip'
import { OptionDropdown } from '@/components/model/shared/option-dropdown'
import type { LlmProviderOption } from '@/lib/tauri'
import { LLM_PROVIDER_OPTIONS, isLocalProvider } from './options'

export function ProviderSection({
  provider,
  onProviderChange,
}: {
  provider: LlmProviderOption
  onProviderChange?: (provider: LlmProviderOption) => void
}) {
  const current = LLM_PROVIDER_OPTIONS.find((option) => option.value === provider)

  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor="llmProvider" className="flex items-center gap-2">
          <Globe className="size-4 text-muted-foreground" />
          Cleanup provider
          <Badge variant={isLocalProvider(provider) ? 'secondary' : 'default'} className="text-xs">
            {isLocalProvider(provider) ? 'Self-hosted' : 'Cloud'}
          </Badge>
        </Label>
        <InfoTip
          label="Cleanup provider"
          description={current?.hint ?? 'Choose where transcript cleanup runs.'}
        />
      </div>
      <OptionDropdown
        id="llmProvider"
        menuLabel="Cleanup provider"
        value={provider}
        options={LLM_PROVIDER_OPTIONS}
        scrollable
        onChange={(value) => onProviderChange?.(value)}
      />
    </div>
  )
}
