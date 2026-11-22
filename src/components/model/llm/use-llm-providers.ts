import { useEffect, useState } from 'react'
import {
  isTauri,
  listLlmProviders,
  type LlmProviderFormat,
  type LlmProviderInfo,
} from '@/lib/tauri'
import { LLM_PROVIDER_OPTIONS, providerLabel, registerProviderNames } from './options'

const SHARED_KEY_PROVIDERS = new Set(['groq', 'openai', 'openrouter'])

const FALLBACK_FORMATS: Record<string, LlmProviderFormat> = {
  local: 'local',
  azure: 'azure',
  anthropic: 'anthropicCompatible',
  'gcp.gemini': 'geminiNative',
}

const FALLBACK_PROVIDERS: LlmProviderInfo[] = LLM_PROVIDER_OPTIONS.map(({ value, label }) => ({
  id: value,
  name: label,
  format: FALLBACK_FORMATS[value] ?? 'openAiCompatible',
  requiresKey: value !== 'local',
  envHint: null,
  docUrl: null,
  baseUrl: '',
  modelCount: 0,
  category: value === 'local' ? 'local' : 'cloud',
  sharesKeyWithStt: SHARED_KEY_PROVIDERS.has(value),
}))

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

export function useLlmProviders() {
  const desktop = isTauri()
  const [state, setState] = useState<{
    providers: LlmProviderInfo[]
    loading: boolean
    error: string | null
  }>(() => ({
    providers: desktop ? [] : FALLBACK_PROVIDERS,
    loading: desktop,
    error: null,
  }))

  useEffect(() => {
    if (!desktop) {
      registerProviderNames(FALLBACK_PROVIDERS)
      return
    }

    let cancelled = false
    void listLlmProviders()
      .then((providers) => {
        if (cancelled) return
        const resolved = providers.length > 0 ? providers : FALLBACK_PROVIDERS
        registerProviderNames(resolved)
        setState({ providers: resolved, loading: false, error: null })
      })
      .catch((error: unknown) => {
        if (cancelled) return
        registerProviderNames(FALLBACK_PROVIDERS)
        setState({
          providers: FALLBACK_PROVIDERS,
          loading: false,
          error: errorMessage(error),
        })
      })

    return () => {
      cancelled = true
    }
  }, [desktop])

  return {
    ...state,
    labelFor: (id: string) =>
      state.providers.find((provider) => provider.id === id)?.name ?? providerLabel(id),
    optionFor: (id: string) => state.providers.find((provider) => provider.id === id),
  }
}
