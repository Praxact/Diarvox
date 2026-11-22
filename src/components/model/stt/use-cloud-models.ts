import { useCallback, useEffect, useRef, useState } from 'react'
import { isTauri, listCloudSttModels, type CloudSttModel } from '@/lib/tauri'

type CloudModels = {
  provider: string
  models: CloudSttModel[]
  error: string | null
}

/** One provider round-trip. Never touches state, so the mount effect and the
 *  refresh button can share it without tripping React's effect rules. */
async function fetchCloudModels(
  provider: string,
): Promise<Pick<CloudModels, 'models' | 'error'>> {
  try {
    const result = await listCloudSttModels(provider)
    return { models: result.models, error: result.error }
  } catch (error) {
    return {
      models: [],
      error: error instanceof Error ? error.message : String(error),
    }
  }
}

/** Live catalog for the selected cloud provider. `models` stays null until the
 *  first answer, so callers fall back to the curated list. */
export function useCloudSttModels(provider: string) {
  const [loaded, setLoaded] = useState<CloudModels | null>(null)
  const [loading, setLoading] = useState(false)
  const requestId = useRef(0)

  useEffect(() => {
    if (provider === 'local' || !isTauri()) return
    let cancelled = false
    void fetchCloudModels(provider).then((result) => {
      if (!cancelled) setLoaded({ provider, ...result })
    })
    return () => {
      cancelled = true
    }
  }, [provider])

  const refresh = useCallback(async () => {
    const id = ++requestId.current
    setLoading(true)
    try {
      const result = await fetchCloudModels(provider)
      if (id === requestId.current) setLoaded({ provider, ...result })
    } finally {
      if (id === requestId.current) setLoading(false)
    }
  }, [provider])

  // A provider switch must not show the previous provider's models.
  const current = loaded?.provider === provider ? loaded : null
  return { models: current?.models ?? null, error: current?.error ?? null, loading, refresh }
}
