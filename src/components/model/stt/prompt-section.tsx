"use client"

import { InfoTip } from '@/components/model/shared/info-tip'
import { Badge } from '@/components/ui/badge'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'

export function PromptSection({
  initialPrompt,
  onInitialPromptChange,
}: {
  initialPrompt: string
  onInitialPromptChange?: (s: string) => void
}) {
  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor="initialPrompt">
          Model prompt <Badge variant="outline" className="text-xs">domain hint</Badge>
        </Label>
        <InfoTip
          label="Model prompt"
          description="Optional hint for the model, like knife sharpening or kitchen tools. Leave it empty for no prompt."
        />
      </div>
      <Input
        id="initialPrompt"
        type="text"
        value={initialPrompt}
        onChange={(e) => onInitialPromptChange?.(e.target.value)}
        placeholder="The user is dictating in English. Transcribe clearly with proper punctuation."
        className="font-mono text-sm"
      />
    </div>
  )
}

