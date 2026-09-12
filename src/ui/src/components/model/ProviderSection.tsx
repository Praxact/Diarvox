"use client"

import { Globe, ChevronDown } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import {
  PROVIDER_MODEL_OPTIONS,
  WHISPER_PROVIDER_OPTIONS,
  type WhisperProviderOption,
} from './options'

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
      <Label htmlFor="whisperProvider" className="flex items-center gap-2">
        <Globe className="size-4 text-muted-foreground" />
        Whisper provider
        <Badge variant={whisperProvider === 'local' ? 'secondary' : 'default'} className="text-xs">
          {whisperProvider === 'local' ? 'Offline' : 'Cloud'}
        </Badge>
      </Label>
      <DropdownMenu>
        <DropdownMenuTrigger
          id="whisperProvider"
          render={
            <Button variant="outline" className="w-full justify-between font-normal">
              <span className="font-medium">
                {WHISPER_PROVIDER_OPTIONS.find((o) => o.value === whisperProvider)?.label ?? whisperProvider}
              </span>
              <ChevronDown className="size-4 shrink-0 opacity-50" />
            </Button>
          }
        />
        <DropdownMenuContent align="start" className="w-[--anchor-width]">
          <DropdownMenuGroup>
            <DropdownMenuLabel>Whisper provider</DropdownMenuLabel>
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuRadioGroup
            value={whisperProvider}
            onValueChange={(v) => {
              if (v) {
                const provider = v as WhisperProviderOption
                onWhisperProviderChange?.(provider)
                const opts = PROVIDER_MODEL_OPTIONS[provider]
                if (opts && opts.length > 0) {
                  const currentStillValid = opts.some((o) => o.value === whisperModel)
                  if (!currentStillValid) onWhisperModelChange?.(opts[0].value)
                }
              }
            }}
          >
            {WHISPER_PROVIDER_OPTIONS.map((opt) => (
              <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
                <div className="flex flex-col items-start">
                  <span className="font-medium">{opt.label}</span>
                  <span className="text-xs text-muted-foreground">{opt.hint}</span>
                </div>
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>
      <p className="text-xs text-muted-foreground">
        <code className="font-mono">local</code> = offline <code>whisper-cli --device 0</code> (no data leaves device). Cloud = audio
        sent to provider.
      </p>
    </div>
  )
}

export default ProviderSection
