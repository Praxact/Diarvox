"use client"

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { InfoTip } from '@/components/shared/info-tip'
import type { LastErrorInfo } from '@/lib/tauri'

function LastError({
  lastError,
  checking,
}: {
  lastError: LastErrorInfo | null
  checking: boolean
}) {
  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="flex items-center gap-1.5 text-base">
          Last error
          <InfoTip
            label="last error"
            description="Shows the most recent failure from the hotkey dictation flow: capture, transcription, or paste. It clears after a successful dictation and resets when the app restarts. File, Record, and Quick Actions errors are tracked separately."
          />
        </CardTitle>
        <CardDescription>Latest dictation failure.</CardDescription>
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
          <p className="text-sm text-muted-foreground">None. All clear.</p>
        )}
      </CardContent>
    </Card>
  )
}

export default LastError
