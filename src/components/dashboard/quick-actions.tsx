"use client"

import { Info, Mic } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Button } from '@/components/ui/button'
import { TooltipTip } from '@/components/ui/tooltip'
import type { TestDictationResult } from '@/lib/tauri'

function formatDuration(ms: number): string {
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${ms}ms`
}

function cleanupBadge(result: TestDictationResult): {
  tone: 'secondary' | 'outline' | 'destructive'
  text: string
} {
  if (result.cleanup_applied) return { tone: 'secondary', text: 'Cleanup applied' }
  if (result.cleanup_enabled) {
    return {
      tone: result.cleanup_warning ? 'destructive' : 'outline',
      text: 'Cleanup skipped',
    }
  }
  return { tone: 'outline', text: 'Cleanup off' }
}

function resultTitle(result: TestDictationResult): string {
  if (result.cleanup_applied) return 'STT + cleanup'
  return result.cleanup_enabled ? 'STT complete' : 'STT only'
}

function TranscriptBlock({ label, text }: { label: string; text: string }) {
  return (
    <div className="flex flex-col gap-0.5">
      <span className="text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
        {label}
      </span>
      <span className="text-sm whitespace-pre-wrap">
        {text || '(nothing heard; try speaking louder)'}
      </span>
    </div>
  )
}

function TestResultCard({ result }: { result: TestDictationResult }) {
  const badge = cleanupBadge(result)
  return (
    <div
      role="status"
      aria-live="polite"
      className="flex flex-col gap-3 rounded-md border bg-muted/30 p-3"
    >
      <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <span className="font-medium text-foreground">{resultTitle(result)}</span>
        <Badge variant={badge.tone} className="text-xs">
          {badge.text}
        </Badge>
        <span className="tabular-nums">
          STT {formatDuration(result.stt_latency_ms)}
          {result.cleanup_enabled && ` · Cleanup ${formatDuration(result.cleanup_latency_ms)}`}
        </span>
      </div>
      {result.cleanup_applied ? (
        <div className="grid gap-2">
          <TranscriptBlock label="Heard" text={result.raw_transcript} />
          <TranscriptBlock label="Cleaned" text={result.transcript} />
        </div>
      ) : (
        <TranscriptBlock label="Transcript" text={result.transcript} />
      )}
      {result.cleanup_warning && (
        <p className="text-xs text-destructive">
          Cleanup skipped — showing the raw transcript. {result.cleanup_warning}
        </p>
      )}
    </div>
  )
}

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
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={onTest}
            disabled={testing}
            aria-busy={testing}
          >
            <Mic className="h-3.5 w-3.5" />
            {testing ? 'Testing… speak now' : 'Test dictation (3s)'}
          </Button>
          <TooltipTip label="Records the default mic for 3 seconds, transcribes with the saved STT model, then runs the saved cleanup model if cleanup is enabled. Nothing is pasted. Save changes first. Don't hold the hotkey during the test; both can't use the mic at once.">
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
        {testResult && <TestResultCard result={testResult} />}
        {testError && <span className="text-xs text-destructive">{testError}</span>}
      </CardContent>
    </Card>
  )
}

export default QuickActions
