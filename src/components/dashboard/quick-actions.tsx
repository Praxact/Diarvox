"use client"

import { AudioLines, Cpu, Mic, Settings2 } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Button } from '@/components/ui/button'
import type { TestDictationResult } from '@/lib/tauri'

export function QuickActions({
  testing,
  testResult,
  testError,
  onTest,
  onNavigate,
}: {
  testing: boolean
  testResult: TestDictationResult | null
  testError: string | null
  onTest: () => void
  onNavigate: (path: string) => void
}) {
  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="text-base">Quick actions</CardTitle>
        <CardDescription>Verify the pipeline without pasting anywhere.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <Button type="button" variant="outline" size="sm" onClick={onTest} disabled={testing}>
            <Mic className="h-3.5 w-3.5" />
            {testing ? 'Listening… speak now' : 'Test dictation (3s)'}
          </Button>
              <Button type="button" variant="ghost" size="sm" onClick={() => onNavigate('/general')}>
                <Settings2 className="h-3.5 w-3.5" />
                General
              </Button>
              <Button type="button" variant="ghost" size="sm" onClick={() => onNavigate('/models')}>
                <Cpu className="h-3.5 w-3.5" />
                Models
              </Button>
              <Button type="button" variant="ghost" size="sm" onClick={() => onNavigate('/visualizer')}>
                <AudioLines className="h-3.5 w-3.5" />
                Visualizer
              </Button>
        </div>
        {testResult && (
          <div className="flex flex-col gap-1 rounded-md border bg-muted/30 p-3">
            <span className="text-sm">
              {testResult.transcript || '(nothing heard — try speaking louder)'}
            </span>
            <span className="text-xs tabular-nums text-muted-foreground">
              {(testResult.latency_ms / 1000).toFixed(1)}s transcribe
            </span>
          </div>
        )}
        {testError && <span className="text-xs text-destructive">{testError}</span>}
        <p className="text-xs text-muted-foreground">
          Records the default mic for 3 seconds and transcribes — nothing is pasted.
          If the hotkey is held at the same time, the test may fail on mic contention.
        </p>
      </CardContent>
    </Card>
  )
}

export default QuickActions
