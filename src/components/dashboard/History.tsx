"use client"

import { useState } from 'react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Check, Copy } from 'lucide-react'
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from '@/components/ui/tooltip'
import { ScrollArea } from '@/components/ui/scroll-area'
import { copyText, type HistoryEntry } from '@/lib/tauri'

export function History({
  entries,
  onClear,
}: {
  entries: HistoryEntry[]
  onClear: () => Promise<void>
}) {
  const [copiedId, setCopiedId] = useState<number | null>(null)
  const [confirmingClear, setConfirmingClear] = useState(false)
  const [actionError, setActionError] = useState<string | null>(null)

  const handleCopy = async (entry: HistoryEntry) => {
    setActionError(null)
    try {
      await copyText(entry.transcript)
      setCopiedId(entry.at_unix_ms)
      setTimeout(() => setCopiedId((id) => (id === entry.at_unix_ms ? null : id)), 1500)
    } catch (error) {
      setActionError(error instanceof Error ? error.message : String(error))
    }
  }

  const handleExport = () => {
    const blob = new Blob([JSON.stringify(entries, null, 2)], { type: 'application/json' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = 'dictation-history.json'
    a.click()
    URL.revokeObjectURL(url)
  }

  const handleClear = async () => {
    if (!confirmingClear) {
      setConfirmingClear(true)
      return
    }
    setConfirmingClear(false)
    setActionError(null)
    try {
      await onClear()
    } catch (error) {
      setActionError(error instanceof Error ? error.message : String(error))
    }
  }

  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="text-base">History</CardTitle>
        <CardDescription>Recent utterances, newest first. Stored only on this machine.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {/* List is capped at ~5 entries; the scrollbar appears only on overflow. */}
        {entries.length === 0 ? (
          <p className="text-sm text-muted-foreground">No utterances yet — dictate something.</p>
        ) : (
          <ScrollArea viewportClassName="max-h-[340px]">
            <div className="flex flex-col divide-y divide-border rounded-md border">
            {entries.map((entry) => (
              <div key={entry.at_unix_ms} className="flex items-start justify-between gap-2 p-3">
                <div className="flex min-w-0 flex-col gap-1.5">
                  <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                    <span className="tabular-nums">{new Date(entry.at_unix_ms).toLocaleString()}</span>
                    <span className="font-mono">
                      {entry.provider} · {entry.model}
                    </span>
                    <span className="tabular-nums">{(entry.latency_ms / 1000).toFixed(1)}s</span>
                    {!entry.ok && (
                      <Badge variant="destructive" className="text-[10px]">
                        ✗ failed
                      </Badge>
                    )}
                  </div>
                  <span className="line-clamp-2 text-sm">
                    {entry.transcript || '(nothing heard)'}
                  </span>
                </div>
                {entry.ok && entry.transcript && (
                  <div className="flex shrink-0 items-center gap-1">
                    <TooltipProvider>
                      <Tooltip>
                        <TooltipTrigger
                          render={
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-sm"
                              aria-label="Copy transcript"
                              onClick={() => void handleCopy(entry)}
                            >
                              {copiedId === entry.at_unix_ms ? (
                                <Check className="h-3.5 w-3.5" />
                              ) : (
                                <Copy className="h-3.5 w-3.5" />
                              )}
                            </Button>
                          }
                        />
                        <TooltipContent>
                          {copiedId === entry.at_unix_ms ? 'Copied!' : 'Copy transcript'}
                        </TooltipContent>
                      </Tooltip>
                    </TooltipProvider>
                  </div>
                )}
              </div>
            ))}
            </div>
          </ScrollArea>
        )}
        {entries.length > 0 && (
          <div className="flex items-center gap-2">
            <Button type="button" variant="outline" size="sm" onClick={handleExport}>
              Export JSON
            </Button>
            <Button type="button" variant="outline" size="sm" onClick={() => void handleClear()}>
              {confirmingClear ? 'Confirm clear?' : 'Clear history'}
            </Button>
          </div>
        )}
        {actionError && <span className="text-xs text-destructive">{actionError}</span>}
        <p className="text-[11px] text-muted-foreground">
          Stored only on this machine: %APPDATA%\LocalDictation\history.json
        </p>
      </CardContent>
    </Card>
  )
}

export default History
