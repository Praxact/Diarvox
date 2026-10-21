'use client'

import { useState } from 'react'
import { CircleAlert, FlaskConical, Loader2 } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { isTauri, testLlmCleanup, type LlmProviderOption, type LlmTestResult } from '@/lib/tauri'
import { providerLabel } from './options'

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

export function TestSection({
  provider,
  model,
  baseUrl,
  prompt,
  maxTokens,
  temperature,
}: {
  provider: LlmProviderOption
  model: string
  baseUrl: string
  prompt: string
  maxTokens: number
  temperature: number
}) {
  const desktop = isTauri()
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<LlmTestResult | null>(null)
  const [error, setError] = useState<string | null>(null)

  const handleTest = async () => {
    setBusy(true)
    setError(null)
    setResult(null)
    try {
      const tested = await testLlmCleanup({
        provider,
        model,
        baseUrl,
        prompt,
        maxTokens,
        temperature,
      })
      setResult(tested)
    } catch (testError) {
      setError(errorMessage(testError))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="grid gap-2">
      <Label htmlFor="llmTestCleanup" className="flex items-center gap-2">
        <FlaskConical className="size-4 text-muted-foreground" />
        Test cleanup
      </Label>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          id="llmTestCleanup"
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
        <span className="text-xs text-muted-foreground">
          {desktop
            ? `Uses the fixed sample with ${providerLabel(provider)} and the current prompt and generation settings. Save a new key first if you changed it.`
            : 'Cleanup tests run in the desktop app.'}
        </span>
      </div>

      {result && (
        <div
          role="status"
          aria-live="polite"
          className="grid gap-2 rounded-lg border bg-muted/30 p-3"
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
