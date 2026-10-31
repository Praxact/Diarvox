import { useEffect, useState } from 'react'
import {
  isTauri,
  listLlmModels,
  type LlmModelOption,
  type LlmProviderOption,
} from '@/lib/tauri'

export function useLlmModelCatalog(
  provider: LlmProviderOption,
): LlmModelOption[] {
  const [catalog, setCatalog] = useState<{
    provider: LlmProviderOption
    models: LlmModelOption[]
  }>({ provider: '', models: [] })

  useEffect(() => {
    if (!isTauri()) return

    let cancelled = false
    void listLlmModels(provider)
      .then((models) => {
        if (!cancelled) setCatalog({ provider, models })
      })
      .catch(() => {
        if (!cancelled) setCatalog({ provider, models: [] })
      })
    return () => {
      cancelled = true
    }
  }, [provider])

  return catalog.provider === provider ? catalog.models : []
}
