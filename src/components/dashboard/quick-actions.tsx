"use client"

import { Info, Mic } from 'lucide-react'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Button } from '@/components/ui/button'
import { Separator } from '@/components/ui/separator'
import { TooltipTip } from '@/components/ui/tooltip'
import type { TestDictationResult } from '@/lib/tauri'
import { TestCleanupAction } from './test-cleanup-action'

function QuickActions({
  testing,
  testResult,
  testError,
  onTest,
}: {
  testing: boolean
  testResult: TestDictationResult | null
  testError: string | null
  onTest: () => void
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
          <TooltipTip label="Records the default mic for 3 seconds and transcribes. Nothing is pasted. Don't hold the hotkey during the test, both can't use the mic at once.">
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label="About test dictation"
              className="text-muted-foreground"
            >
              <Info aria-hidden />
            </Button>
          </TooltipTip>
        </div>
        {testResult && (
          <div className="flex flex-col gap-1 rounded-md border bg-muted/30 p-3">
            <span className="text-sm">
              {testResult.transcript || '(nothing heard; try speaking louder)'}
            </span>
            <span className="text-xs tabular-nums text-muted-foreground">
              {(testResult.latency_ms / 1000).toFixed(1)}s transcribe
            </span>
          </div>
        )}
        {testError && <span className="text-xs text-destructive">{testError}</span>}
        <Separator />
        <TestCleanupAction />
      </CardContent>
    </Card>
  )
}

export default QuickActions
