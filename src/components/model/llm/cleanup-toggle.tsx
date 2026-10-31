import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { InfoTip } from '@/components/shared/info-tip'

export function LlmCleanupToggle({
  enabled,
  onEnabledChange,
}: {
  enabled: boolean
  onEnabledChange?: (enabled: boolean) => void
}) {
  return (
    <div className="flex items-center justify-between gap-4 rounded-lg border p-4">
      <div className="min-w-0">
        <div className="flex min-w-0 items-center gap-2">
          <Label htmlFor="llmCleanupEnabled">Clean up transcripts</Label>
          <InfoTip
            label="Clean up transcripts"
            description="Removes fillers and fixes punctuation with the selected provider. Off by default."
          />
        </div>
        <p id="llmCleanupEnabled-hint" className="sr-only">
          Removes fillers and fixes punctuation with the selected provider. Off
          by default.
        </p>
      </div>
      <Switch
        id="llmCleanupEnabled"
        checked={enabled}
        onCheckedChange={(value) => onEnabledChange?.(Boolean(value))}
        aria-label="Enable LLM cleanup"
        aria-describedby="llmCleanupEnabled-hint"
      />
    </div>
  )
}
