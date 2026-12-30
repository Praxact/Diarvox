import { useCallback, useEffect, useRef, useState } from 'react'
import { checkForUpdate, type UpdateCheck } from '@/lib/tauri'

export const UPDATE_DISMISSED_STORAGE_KEY = 'diarvox:update-dismissed-version'

export type UpdateCheckStatus = 'idle' | 'checking' | 'done' | 'error'

export interface UpdateCheckState {
  result: UpdateCheck | null
  status: UpdateCheckStatus
  error: string | null
  dismissedVersion: string | null
  check: () => void
  dismiss: () => void
}

function readDismissedVersion(): string | null {
  try {
    return localStorage.getItem(UPDATE_DISMISSED_STORAGE_KEY)
  } catch {
    return null
  }
}

function writeDismissedVersion(version: string): void {
  try {
    localStorage.setItem(UPDATE_DISMISSED_STORAGE_KEY, version)
  } catch {
    // Storage unavailable — the dismissal still applies for this session.
  }
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

export function useUpdateCheck(): UpdateCheckState {
  const [result, setResult] = useState<UpdateCheck | null>(null)
  const [status, setStatus] = useState<UpdateCheckStatus>('idle')
  const [error, setError] = useState<string | null>(null)
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(readDismissedVersion)
  const statusRef = useRef<UpdateCheckStatus>('idle')
  const mountedRef = useRef(true)
  const initialCheckStartedRef = useRef(false)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const check = useCallback(() => {
    if (statusRef.current === 'checking') return
    statusRef.current = 'checking'
    setStatus('checking')
    setError(null)
    checkForUpdate()
      .then((next) => {
        if (!mountedRef.current) return
        statusRef.current = 'done'
        setStatus('done')
        if (next !== null) setResult(next)
      })
      .catch((reason: unknown) => {
        if (!mountedRef.current) return
        statusRef.current = 'error'
        setStatus('error')
        setError(errorMessage(reason))
      })
  }, [])

  // Check once on mount. The ref guard keeps StrictMode's double effect
  // from firing a second request.
  useEffect(() => {
    if (initialCheckStartedRef.current) return
    initialCheckStartedRef.current = true
    check()
  }, [check])

  const dismiss = useCallback(() => {
    if (!result?.updateAvailable) return
    writeDismissedVersion(result.latestVersion)
    setDismissedVersion(result.latestVersion)
  }, [result])

  return { result, status, error, dismissedVersion, check, dismiss }
}
