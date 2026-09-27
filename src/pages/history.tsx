"use client"

import { useEffect, useState } from 'react'
import { History } from '@/components/history/history-log'
import LastError from '@/components/history/last-error'
import {
  clearHistory,
  getLastError,
  listHistory,
  type HistoryEntry,
  type LastErrorInfo,
} from '@/lib/tauri'

export default function HistoryPage() {
  const [entries, setEntries] = useState<HistoryEntry[]>([])
  const [lastError, setLastError] = useState<LastErrorInfo | null>(null)
  const [checking, setChecking] = useState(true)

  useEffect(() => {
    let cancelled = false
    Promise.all([getLastError(), listHistory()])
      .then(([e, hist]) => {
        if (cancelled) return
        setLastError(e)
        setEntries(hist)
      })
      .catch((error: unknown) => {
        console.error('history load failed', error)
      })
      .finally(() => {
        if (!cancelled) setChecking(false)
      })
    return () => {
      cancelled = true
    }
  }, [])

  const handleClearHistory = async () => {
    await clearHistory()
    setEntries([])
  }

  return (
    <div className="bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        <History entries={entries} onClear={() => handleClearHistory()} />
        <LastError lastError={lastError} checking={checking} />
      </div>
    </div>
  )
}
