'use client'

import { useState, type ReactNode } from 'react'
import { CircleAlert, FlaskConical, LoaderCircle } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { InfoTip } from '@/components/shared/info-tip'
import { isTauri, testLocalModel, type LocalModelTestResult } from '@/lib/tauri'

type TestState =
  | { status: 'idle' | 'testing' }
  | { status: 'done'; result: LocalModelTestResult }
  | { status: 'failed'; error: string }

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

type Verdict = { label: string; detail?: string }

/** Empty output is a failure, not silence: the bundled clip always contains
 *  speech. A non-matching transcript is advisory — the user still sees it. */
function verdictFor(result: LocalModelTestResult): Verdict {
  if (!result.transcript) {
    return {
      label: 'No output',
      detail:
        'The sample contains speech, but the model returned nothing. Check the model file or try another model.',
    }
  }
  if (!result.matches_reference) {
    return {
      label: 'Unexpected output',
      detail:
        'The transcript did not match the sample. Check the model file, quantization, or transcription device.',
    }
  }
  return { label: 'Model works' }
}

function TestResult({ result }: { result: LocalModelTestResult }) {
  const verdict = verdictFor(result)
  return (
    <div role="status" className="rounded-lg border bg-muted/30 p-3">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <span className="text-sm font-medium">{verdict.label}</span>
        <span className="text-xs tabular-nums text-muted-foreground">
          Transcribed in {(result.latency_ms / 1000).toFixed(1)}s
        </span>
      </div>
      {verdict.detail && (
        <p className="mt-1 text-xs text-muted-foreground">{verdict.detail}</p>
      )}
      {result.transcript && (
        <p className="mt-1 text-xs break-words text-muted-foreground">
          “{result.transcript}”
        </p>
      )}
    </div>
  )
}

/**
 * Local equivalent of the cloud "Test key" button: transcribes the bundled
 * probe clip on this machine so users can verify the selected weights work
 * before relying on them. Audio never leaves the device.
 *
 * Keyed by model at the call site, so switching models discards the previous
 * result. The backend rejects a second concurrent run.
 */
export function LocalModelTest({
  model,
  downloaded,
  downloading,
  action,
}: {
  model: string
  downloaded: boolean
  downloading: boolean
  action?: ReactNode
}) {
  const desktop = isTauri()
  const [state, setState] = useState<TestState>({ status: 'idle' })

  const run = async () => {
    setState({ status: 'testing' })
    try {
      const result = await testLocalModel(model)
      setState({ status: 'done', result })
    } catch (error) {
      setState({ status: 'failed', error: errorMessage(error) })
    }
  }

  const testing = state.status === 'testing'
  const disabled = !desktop || !downloaded || downloading || testing

  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={run}
          disabled={disabled}
          aria-busy={testing}
          className="gap-1.5"
        >
          {testing ? (
            <LoaderCircle aria-hidden className="size-3.5 animate-spin" />
          ) : (
            <FlaskConical aria-hidden className="size-3.5" />
          )}
          {testing ? 'Testing…' : 'Test model'}
        </Button>
        {action}
        <span className="text-xs text-muted-foreground">
          Transcribes a short built-in sample on this device. On CPU this can
          take a minute or more.
        </span>
        <InfoTip
          label="Test model"
          description="Runs the selected local model on a bundled speech sample and shows what it heard. Time includes model load and inference. Nothing is recorded or uploaded."
        />
      </div>
      {state.status === 'done' && <TestResult result={state.result} />}
      {state.status === 'failed' && (
        <p role="alert" className="flex items-start gap-1.5 text-xs text-destructive">
          <CircleAlert aria-hidden className="mt-px size-3.5 shrink-0" />
          <span>{state.error}</span>
        </p>
      )}
    </div>
  )
}
