"use client"

import { Globe } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import {
  PROVIDER_MODEL_OPTIONS,
  WHISPER_PROVIDER_OPTIONS,
  type WhisperProviderOption,
} from './options'
import { InfoTip } from '@/components/model/shared/info-tip'
import { OptionDropdown } from '@/components/model/shared/option-dropdown'

export function ProviderSection({
  whisperProvider,
  onWhisperProviderChange,
  whisperModel,
  onWhisperModelChange,
}: {
  whisperProvider: string
  onWhisperProviderChange?: (p: string) => void
  whisperModel: string
  onWhisperModelChange?: (m: string) => void
}) {
  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor="whisperProvider" className="flex items-center gap-2">
          <Globe className="size-4 text-muted-foreground" />
          Whisper provider
          <Badge variant={whisperProvider === 'local' ? 'secondary' : 'default'} className="text-xs">
            {whisperProvider === 'local' ? 'Offline' : 'Cloud'}
          </Badge>
        </Label>
        <InfoTip
          label="Whisper provider"
          description="Local runs offline on this device. Nothing leaves it. Cloud sends your audio to the provider."
        />
      </div>
      <OptionDropdown
        id="whisperProvider"
        menuLabel="Whisper provider"
        value={whisperProvider}
        options={WHISPER_PROVIDER_OPTIONS}
        onChange={(v) => {
          const provider = v as WhisperProviderOption
          onWhisperProviderChange?.(provider)
          const opts = PROVIDER_MODEL_OPTIONS[provider]
          if (opts && opts.length > 0) {
            const currentStillValid = opts.some((o) => o.value === whisperModel)
            if (!currentStillValid) onWhisperModelChange?.(opts[0].value)
          }
        }}
      />
    </div>
  )
}

