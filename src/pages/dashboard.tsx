"use client"

import { useCallback, useEffect, useEffectEvent, useState } from 'react'
import { listen } from '@tauri-apps/api/event'
import Readiness from '@/components/dashboard/Readiness'
import QuickActions from '@/components/dashboard/quick-actions'
import Stats from '@/components/dashboard/Stats'
import {
  getHealth,
  listHistory,
  testDictation,
  type HealthSnapshot,
  type HistoryEntry,
  type TestDictationResult,
} from '@/lib/tauri'

export default function DashboardPage() {
  const [health, setHealth] = useState<HealthSnapshot | null>(null)
  const [checking, setChecking] = useState(true)
  const [testing, setTesting] = useState(false)
  const [testResult, setTestResult] = useState<TestDictationResult | null>(null)
  const [testError, setTestError] = useState<string | null>(null)
  const [entries, setEntries] = useState<HistoryEntry[]>([])

  const fetchStatus = useCallback(async () => {
    try {
      setHealth(await getHealth())
    } catch (error) {
      console.error('dashboard refresh failed', error)
    }
  }, [])

  const refresh = useCallback(async () => {
    setChecking(true)
    try {
      await fetchStatus()
    } finally {
      setChecking(false)
    }
  }, [fetchStatus])

  const loadHistory = useCallback(async () => {
    try {
      setEntries(await listHistory())
    } catch (error) {
      console.error('dashboard history load failed', error)
    }
  }, [])

  const onFocusEffect = useEffectEvent(() => {
    void refresh()
    void loadHistory()
  })

  useEffect(() => {
    let cancelled = false
    Promise.all([getHealth(), listHistory()])
      .then(([h, hist]) => {
        if (cancelled) return
        setHealth(h)
        setEntries(hist)
      })
      .catch((error: unknown) => {
        console.error('dashboard refresh failed', error)
      })
      .finally(() => {
        if (!cancelled) setChecking(false)
      })
    window.addEventListener('focus', onFocusEffect)
    return () => {
      cancelled = true
      window.removeEventListener('focus', onFocusEffect)
    }
  }, [])

  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    ;(async () => {
      try {
        const stop = await listen<{ file: string; downloaded: number; total: number }>(
          'whisper:download-progress',
          (event) => {
            const { downloaded, total } = event.payload
            if (total > 0 && downloaded >= total) void fetchStatus()
          },
        )
        if (cancelled) stop()
        else unlisten = stop
      } catch {
        // Browser dev has no Tauri event bridge.
      }
    })()
    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [fetchStatus])

  const runTest = async () => {
    setTesting(true)
    setTestError(null)
    setTestResult(null)
    try {
      setTestResult(await testDictation())
    } catch (error) {
      setTestError(error instanceof Error ? error.message : String(error))
    } finally {
      setTesting(false)
    }
  }

  return (
    <div className="bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        <Stats entries={entries} />
        <QuickActions
          testing={testing}
          testResult={testResult}
          testError={testError}
          onTest={() => void runTest()}
        />
        <Readiness health={health} checking={checking} onRefresh={() => void refresh()} />
      </div>
    </div>
  )
}
