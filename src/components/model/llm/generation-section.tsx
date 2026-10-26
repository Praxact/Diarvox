'use client'

import { ChevronDown, ChevronUp, Gauge, Thermometer } from 'lucide-react'
import { InfoTip } from '@/components/model/shared/info-tip'
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from '@/components/ui/input-group'
import { Label } from '@/components/ui/label'
import { Slider } from '@/components/ui/slider'
import {
  LLM_MAX_TOKENS_MAX,
  LLM_MAX_TOKENS_MIN,
  LLM_TEMPERATURE_MAX,
  LLM_TEMPERATURE_MIN,
} from '@/lib/tauri'
import { validateLlmMaxTokens, validateLlmTemperature } from './options'

const MAX_TOKENS_STEP = 256

function clampMaxTokens(value: number) {
  if (Number.isNaN(value)) return LLM_MAX_TOKENS_MIN
  return Math.min(LLM_MAX_TOKENS_MAX, Math.max(LLM_MAX_TOKENS_MIN, Math.trunc(value)))
}

export function GenerationSection({
  maxTokens,
  onMaxTokensChange,
  temperature,
  onTemperatureChange,
}: {
  maxTokens: number
  onMaxTokensChange?: (maxTokens: number) => void
  temperature: number
  onTemperatureChange?: (temperature: number) => void
}) {
  const maxTokensError = validateLlmMaxTokens(maxTokens)
  const temperatureError = validateLlmTemperature(temperature)
  const maxTokensHint = `Caps the cleaned transcript length (${LLM_MAX_TOKENS_MIN}–${LLM_MAX_TOKENS_MAX}).`
  const temperatureHint = '0 keeps cleanup deterministic; higher values allow more variation.'

  const stepMaxTokens = (delta: number) => {
    const next = clampMaxTokens(maxTokens + delta)
    if (next !== maxTokens) onMaxTokensChange?.(next)
  }

  return (
    <div className="grid gap-4 sm:grid-cols-2">
      <div className="grid gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <Label htmlFor="llmMaxTokens" className="flex items-center gap-2">
            <Gauge className="size-4 text-muted-foreground" />
            Max output tokens
          </Label>
          <InfoTip label="Max output tokens" description={maxTokensHint} />
        </div>
        <InputGroup>
          <InputGroupInput
            id="llmMaxTokens"
            type="text"
            inputMode="numeric"
            pattern="[0-9]*"
            autoComplete="off"
            value={maxTokens}
            onChange={(event) => {
              const digits = event.target.value.replace(/\D/g, '')
              if (digits === '') {
                onMaxTokensChange?.(0)
                return
              }
              const parsed = Number(digits)
              onMaxTokensChange?.(Number.isFinite(parsed) ? parsed : LLM_MAX_TOKENS_MAX)
            }}
            onBlur={(event) => {
              const digits = event.currentTarget.value.replace(/\D/g, '')
              const clamped = clampMaxTokens(digits === '' ? 0 : Number(digits))
              if (clamped !== maxTokens) onMaxTokensChange?.(clamped)
            }}
            onKeyDown={(event) => {
              if (event.key === 'ArrowUp') {
                event.preventDefault()
                stepMaxTokens(MAX_TOKENS_STEP)
              } else if (event.key === 'ArrowDown') {
                event.preventDefault()
                stepMaxTokens(-MAX_TOKENS_STEP)
              } else if (event.key === 'Enter') {
                event.currentTarget.blur()
              }
            }}
            aria-invalid={maxTokensError ? true : undefined}
            aria-describedby={
              maxTokensError ? 'llmMaxTokens-hint llmMaxTokens-error' : 'llmMaxTokens-hint'
            }
          />
          <InputGroupAddon align="inline-end" className="mr-0! h-full flex-col gap-0 py-0 pr-1">
            <InputGroupButton
              size="xs"
              className="h-1/2 w-6 cursor-pointer rounded-sm px-0"
              disabled={maxTokens >= LLM_MAX_TOKENS_MAX}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => stepMaxTokens(MAX_TOKENS_STEP)}
              aria-label="Increase max output tokens"
            >
              <ChevronUp className="size-3" />
            </InputGroupButton>
            <InputGroupButton
              size="xs"
              className="h-1/2 w-6 cursor-pointer rounded-sm px-0"
              disabled={maxTokens <= LLM_MAX_TOKENS_MIN}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => stepMaxTokens(-MAX_TOKENS_STEP)}
              aria-label="Decrease max output tokens"
            >
              <ChevronDown className="size-3" />
            </InputGroupButton>
          </InputGroupAddon>
        </InputGroup>
        <p id="llmMaxTokens-hint" className="sr-only">
          {maxTokensHint}
        </p>
        {maxTokensError && (
          <p id="llmMaxTokens-error" role="alert" className="text-xs text-destructive">
            {maxTokensError}
          </p>
        )}
      </div>

      <div className="grid gap-2">
        <div className="flex items-center justify-between gap-2">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <Label id="llmTemperature-label" className="flex items-center gap-2">
              <Thermometer className="size-4 text-muted-foreground" />
              Temperature
            </Label>
            <InfoTip label="Temperature" description={temperatureHint} />
          </div>
          <span aria-hidden="true" className="shrink-0 text-sm tabular-nums text-muted-foreground">
            {temperature}
          </span>
        </div>
        <Slider
          id="llmTemperature"
          aria-labelledby="llmTemperature-label"
          aria-describedby={
            temperatureError ? 'llmTemperature-hint llmTemperature-error' : 'llmTemperature-hint'
          }
          min={LLM_TEMPERATURE_MIN}
          max={LLM_TEMPERATURE_MAX}
          step={0.1}
          value={temperature}
          onValueChange={(value) => {
            if (typeof value === 'number') onTemperatureChange?.(value)
          }}
          className="py-2.5"
        />
        <p id="llmTemperature-hint" className="sr-only">
          {temperatureHint}
        </p>
        {temperatureError && (
          <p id="llmTemperature-error" role="alert" className="text-xs text-destructive">
            {temperatureError}
          </p>
        )}
      </div>
    </div>
  )
}
