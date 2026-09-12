"use client"

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import type { LastErrorInfo } from '@/lib/tauri'

export function LastError({
  lastError,
  checking,
}: {
  lastError: LastErrorInfo | null
  checking: boolean
}) {
  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="text-base">Last error</CardTitle>
        <CardDescription>Most recent dictation failure, if any.</CardDescription>
      </CardHeader>
      <CardContent>
        {checking ? (
          <p className="text-sm text-muted-foreground">Checking…</p>
        ) : lastError ? (
          <div className="flex flex-col gap-1">
            <span className="text-sm">{lastError.message}</span>
            <span className="text-xs text-muted-foreground">
              {new Date(lastError.at_unix_ms).toLocaleString()}
            </span>
          </div>
        ) : (
          <p className="text-sm text-muted-foreground">None — all clear.</p>
        )}
      </CardContent>
    </Card>
  )
}

export default LastError
