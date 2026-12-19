import { useCallback, useEffect, useRef, useState } from 'react'
import { getDevices } from '@/lib/tauri'

export interface MicDevice {
  id: string
  label: string
}

export const SYSTEM_DEFAULT_MIC_ID = 'default'
export const SYSTEM_DEFAULT_MIC_LABEL = 'System default microphone'
const MIC_DEVICE_POLL_MS = 3000

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

export function toMicDevices(names: string[]): MicDevice[] {
  const devices: MicDevice[] = [
    { id: SYSTEM_DEFAULT_MIC_ID, label: SYSTEM_DEFAULT_MIC_LABEL },
  ]
  const seen = new Set<string>()
  for (const rawName of names) {
    const name = rawName.trim()
    if (!name || name === SYSTEM_DEFAULT_MIC_ID || seen.has(name)) continue
    seen.add(name)
    devices.push({ id: name, label: name })
  }
  return devices
}

export function useMicDevices({ enabled }: { enabled: boolean }) {
  const [devices, setDevices] = useState<MicDevice[]>(() => toMicDevices([]))
  const [isRefreshing, setIsRefreshing] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const requestIdRef = useRef(0)

  const loadDevices = useCallback(async () => {
    const requestId = ++requestIdRef.current
    try {
      const names = await getDevices()
      if (requestId !== requestIdRef.current) return
      setDevices(toMicDevices(names))
      setError(null)
    } catch (refreshError) {
      if (requestId !== requestIdRef.current) return
      setError(errorMessage(refreshError))
    } finally {
      if (requestId === requestIdRef.current) setIsRefreshing(false)
    }
  }, [])

  const refresh = useCallback(() => {
    setIsRefreshing(true)
    void loadDevices()
  }, [loadDevices])

  const refreshSilently = useCallback(() => {
    void loadDevices()
  }, [loadDevices])

  useEffect(() => {
    const requestId = ++requestIdRef.current
    void getDevices()
      .then((names) => {
        if (requestId !== requestIdRef.current) return
        setDevices(toMicDevices(names))
        setError(null)
      })
      .catch((refreshError: unknown) => {
        if (requestId !== requestIdRef.current) return
        setError(errorMessage(refreshError))
      })
    return () => {
      requestIdRef.current += 1
    }
  }, [])

  useEffect(() => {
    const refreshOnFocus = () => {
      refreshSilently()
    }
    const refreshWhenVisible = () => {
      if (document.visibilityState === 'visible') refreshSilently()
    }
    window.addEventListener('focus', refreshOnFocus)
    document.addEventListener('visibilitychange', refreshWhenVisible)
    return () => {
      window.removeEventListener('focus', refreshOnFocus)
      document.removeEventListener('visibilitychange', refreshWhenVisible)
    }
  }, [refreshSilently])

  useEffect(() => {
    if (!enabled) return
    const timer = window.setInterval(() => {
      refreshSilently()
    }, MIC_DEVICE_POLL_MS)
    return () => window.clearInterval(timer)
  }, [enabled, refreshSilently])

  return { devices, isRefreshing, error, refresh }
}
