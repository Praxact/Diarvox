"use client"

import { useCallback, useEffect, useEffectEvent, useState } from 'react'
import Readiness from '@/components/dashboard/Readiness'
import LastError from '@/components/dashboard/last-error'
import QuickActions from '@/components/dashboard/quick-actions'
import History from '@/components/dashboard/History'
import Stats from '@/components/dashboard/Stats'
import {
  clearHistory,
  getHealth,
  getLastError,
  listHistory,
  testDictation,
  type HealthSnapshot,
  type HistoryEntry,
  type LastErrorInfo,
  type TestDictationResult,
} from '@/lib/tauri'

export default function DashboardPage({ onNavigate }: { onNavigate: (path: string) => void }) {
  const [health, setHealth] = useState<HealthSnapshot | null>(null)
  const [lastError, setLastError] = useState<LastErrorInfo | null>(null)
  const [checking, setChecking] = useState(true)
  const [testing, setTesting] = useState(false)
  const [testResult, setTestResult] = useState<TestDictationResult | null>(null)
  const [testError, setTestError] = useState<string | null>(null)
  const [entries, setEntries] = useState<HistoryEntry[]>([])

  const fetchStatus = useCallback(async () => {
    try {
      const [h, e] = await Promise.all([getHealth(), getLastError()])
      setHealth(h)
      setLastError(e)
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

  const handleClearHistory = async () => {
    await clearHistory()
    setEntries([])
  }

  const onFocusEffect = useEffectEvent(() => {
    void refresh()
    void loadHistory()
  })

  useEffect(() => {
    let cancelled = false
    Promise.all([getHealth(), getLastError(), listHistory()])
      .then(([h, e, hist]) => {
        if (cancelled) return
        setHealth(h)
        setLastError(e)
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
          onNavigate={onNavigate}
        />
        <Readiness health={health} checking={checking} onRefresh={() => void refresh()} />
        <LastError lastError={lastError} checking={checking} />
        <History entries={entries} onClear={() => handleClearHistory()} />
      </div>
    </div>
  )
}
