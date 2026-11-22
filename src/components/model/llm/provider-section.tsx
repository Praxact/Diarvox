'use client'

import { useState } from 'react'
import { Globe, RefreshCw } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { InfoTip } from '@/components/shared/info-tip'
import {
  OptionDropdown,
  type OptionGroup,
  type OptionItem,
} from '@/components/model/shared/option-dropdown'
import {
  isTauri,
  refreshLlmProviderCatalog,
  type CatalogRefresh,
  type LlmProviderInfo,
  type LlmProviderOption,
} from '@/lib/tauri'
import { isLocalProvider } from './options'
import { useLlmProviders } from './use-llm-providers'

function providerHint(info: LlmProviderInfo): string {
  if (info.format === 'local') {
    return 'OpenAI-compatible endpoint such as Ollama or LM Studio'
  }
  const parts = ['Cloud']
  if (info.modelCount > 0) parts.push(`${info.modelCount} models`)
  return parts.join(' · ')
}

function toOption(info: LlmProviderInfo): OptionItem {
  return {
    value: info.id,
    label: info.name,
    hint: providerHint(info),
  }
}

function RefreshProviders() {
  const [pending, setPending] = useState(false)
  const [result, setResult] = useState<CatalogRefresh | null>(null)
  const [error, setError] = useState<string | null>(null)

  const refresh = async () => {
    setPending(true)
    setError(null)
    setResult(null)
    try {
      setResult(await refreshLlmProviderCatalog())
    } catch (refreshError) {
      setError(refreshError instanceof Error ? refreshError.message : String(refreshError))
    } finally {
      setPending(false)
    }
  }

  return (
    <div className="grid gap-1">
      <Button
        type="button"
        variant="ghost"
        size="sm"
        className="w-fit"
        disabled={pending}
        onClick={() => void refresh()}
      >
        <RefreshCw className={pending ? 'animate-spin' : undefined} />
        Refresh providers
      </Button>
      {result && (
        <p role="status" className="text-xs text-muted-foreground">
          Updated {result.providerCount} providers from {result.source} at{' '}
          {result.generatedAt}. Restart Diarvox to use the refreshed catalog.
        </p>
      )}
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
    </div>
  )
}

export function ProviderSection({
  provider,
  onProviderChange,
}: {
  provider: LlmProviderOption
  onProviderChange?: (provider: LlmProviderOption) => void
}) {
  const { providers, loading, error, optionFor } = useLlmProviders()
  const groups: OptionGroup[] = [
    {
      label: 'Self-hosted',
      options: providers.filter((item) => item.category === 'local').map(toOption),
    },
    {
      label: 'Popular',
      options: providers.filter((item) => item.category === 'popular').map(toOption),
    },
    {
      label: 'All providers',
      options: providers.filter((item) => item.category === 'cloud').map(toOption),
    },
  ].filter((group) => group.options.length > 0)
  const options = groups.flatMap((group) => group.options)
  const current = optionFor(provider)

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
          description={
            current ? providerHint(current) : 'Choose where transcript cleanup runs.'
          }
        />
      </div>
      <OptionDropdown
        id="llmProvider"
        menuLabel="Cleanup provider"
        value={provider}
        options={options}
        groups={groups}
        searchable
        scrollable
        onChange={(value) => onProviderChange?.(value)}
      />
      {loading && <p className="text-xs text-muted-foreground">Loading providers…</p>}
      {error && (
        <p role="alert" className="text-xs text-destructive">
          Couldn't load the provider catalog. {error}
        </p>
      )}
      {isTauri() && <RefreshProviders />}
    </div>
  )
}
