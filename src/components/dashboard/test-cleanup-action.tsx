'use client'

import { useState } from 'react'
import { CircleAlert, FlaskConical, Info, Loader2 } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { TooltipTip } from '@/components/ui/tooltip'
import { getSettings, isTauri, testLlmCleanup, type LlmTestResult } from '@/lib/tauri'

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

export function TestCleanupAction() {
  const desktop = isTauri()
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<LlmTestResult | null>(null)
  const [error, setError] = useState<string | null>(null)
  const helpText = desktop
    ? 'Uses the fixed sample with the saved cleanup provider, prompt, and generation settings. Save any changes first.'
    : 'Cleanup tests run in the desktop app.'

  const handleTest = async () => {
    setBusy(true)
    setError(null)
    setResult(null)
    try {
      const settings = await getSettings()
      const tested = await testLlmCleanup({
        provider: settings.llmProvider,
        model: settings.llmModel,
        baseUrl: settings.llmBaseUrl,
        prompt: settings.llmPrompt,
        maxTokens: settings.llmMaxTokens,
        temperature: settings.llmTemperature,
      })
      setResult(tested)
    } catch (testError) {
      setError(errorMessage(testError))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!desktop || busy}
          aria-busy={busy}
          onClick={() => void handleTest()}
        >
          {busy ? (
            <Loader2 data-icon="inline-start" className="animate-spin" aria-hidden />
          ) : (
            <FlaskConical data-icon="inline-start" aria-hidden />
          )}
          {busy ? 'Testing…' : 'Test cleanup'}
        </Button>
        <TooltipTip label={helpText}>
          <Button
            type="button"
            variant="ghost"
            size="icon-xs"
            aria-label="About test cleanup"
            className="text-muted-foreground"
          >
            <Info aria-hidden />
          </Button>
        </TooltipTip>
      </div>

      {result && (
        <div
          role="status"
          aria-live="polite"
          className="flex flex-col gap-2 rounded-md border bg-muted/30 p-3"
        >
          <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <span className="font-medium text-foreground">Cleaned sample</span>
            <Badge variant="secondary" className="text-xs tabular-nums">
              {result.latencyMs} ms
            </Badge>
            <span className="truncate">
              {result.provider} · {result.model}
            </span>
          </div>
          <p className="text-sm whitespace-pre-wrap">{result.cleaned}</p>
        </div>
      )}

      {error && (
        <Alert variant="destructive">
          <CircleAlert />
          <AlertTitle>Cleanup test failed</AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}
    </div>
  )
}
