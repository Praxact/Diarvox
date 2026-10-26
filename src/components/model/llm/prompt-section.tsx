'use client'

import { MessageSquareText } from 'lucide-react'
import { InfoTip } from '@/components/model/shared/info-tip'
import { Label } from '@/components/ui/label'
import { ScrollArea } from '@/components/ui/scroll-area'
import { LLM_PROMPT_MAX_CHARS } from '@/lib/tauri'
import { cn } from '@/lib/utils'
import { validateLlmPrompt } from './options'

export function PromptSection({
  prompt,
  onPromptChange,
}: {
  prompt: string
  onPromptChange?: (prompt: string) => void
}) {
  const error = validateLlmPrompt(prompt)
  const hint =
    'The transcript is added automatically. Keep the default rules or tailor them to your workflow.'

  return (
    <div className="grid gap-2">
      <div className="flex items-center justify-between gap-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Label htmlFor="llmPrompt" className="flex items-center gap-2">
            <MessageSquareText className="size-4 text-muted-foreground" />
            Cleanup instructions
          </Label>
          <InfoTip label="Cleanup instructions" description={hint} />
        </div>
        <span className="shrink-0 text-xs tabular-nums text-muted-foreground">
          {prompt.length} / {LLM_PROMPT_MAX_CHARS}
        </span>
      </div>
      <ScrollArea
        className={cn(
          'h-40 rounded-lg border border-input bg-transparent transition-colors focus-within:border-ring focus-within:ring-3 focus-within:ring-ring/50 dark:bg-input/30',
          error &&
            'border-destructive ring-3 ring-destructive/20 focus-within:border-destructive focus-within:ring-destructive/20 dark:border-destructive/50 dark:ring-destructive/40'
        )}
        viewportClassName="h-full w-full overscroll-none focus-visible:outline-none focus-visible:ring-0"
      >
        <textarea
          id="llmPrompt"
          value={prompt}
          onChange={(event) => onPromptChange?.(event.target.value)}
          rows={1}
          autoComplete="off"
          spellCheck
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? 'llmPrompt-hint llmPrompt-error' : 'llmPrompt-hint'}
          className="block min-h-full w-full resize-none overflow-hidden bg-transparent py-2 pl-2.5 pr-4 text-sm outline-none field-sizing-content"
        />
      </ScrollArea>
      <p id="llmPrompt-hint" className="sr-only">
        {hint}
      </p>
      {error && (
        <p id="llmPrompt-error" role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
    </div>
  )
}
