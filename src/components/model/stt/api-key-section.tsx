"use client"

import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useTauriSubscription } from '@/hooks/use-tauri-subscription'
import { listenProviderKeyChanged } from '@/lib/tauri'
import { InfoTip } from '../shared/info-tip'
import { isSharedKeyProvider } from '../shared/provider-keys'
import { WHISPER_PROVIDER_OPTIONS } from './options'

export function ApiKeySection({ whisperProvider }: { whisperProvider: string }) {
  const [apiKey, setApiKey] = useState('')
  const [apiKeyStatus, setApiKeyStatus] = useState<Record<string, boolean>>({})
  const [showKey, setShowKey] = useState(false)
  const shared = isSharedKeyProvider(whisperProvider)
  const providerLabel =
    WHISPER_PROVIDER_OPTIONS.find((o) => o.value === whisperProvider)?.label ?? whisperProvider
  const helpText = shared
    ? 'Shared with LLM cleanup when the same provider is selected. Stored in Windows Credential Manager; never in settings.json.'
    : 'Stored in the OS keychain (Windows Credential Manager). Never in settings.json.'

  useTauriSubscription((isCancelled) =>
    listenProviderKeyChanged(({ provider, hasKey }) => {
      if (isCancelled()) return
      setApiKeyStatus((previous) => ({ ...previous, [provider]: hasKey }))
    }),
  )

  useEffect(() => {
    let cancelled = false
    ;(async () => {
      if (whisperProvider === 'local') return
      try {
        const hasKey = await invoke<boolean>('get_api_key_status', { provider: whisperProvider })
        if (!cancelled) setApiKeyStatus((prev) => ({ ...prev, [whisperProvider]: hasKey }))
      } catch {
        // not in Tauri
      }
    })()
    return () => {
      cancelled = true
    }
  }, [whisperProvider])

  const handleApiKeySave = async () => {
    const key = apiKey.trim()
    try {
      await invoke('set_api_key', { provider: whisperProvider, key })
      setApiKeyStatus((prev) => ({ ...prev, [whisperProvider]: key.length > 0 }))
      setApiKey('')
    } catch (e) {
      console.error('set_api_key failed', e)
    }
  }

  return (
    <div className="grid gap-2 rounded-lg border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor="apiKey" className="flex items-center gap-2">
          API key for {providerLabel}
          <Badge variant={apiKeyStatus[whisperProvider] ? 'secondary' : 'outline'} className="text-xs">
            {apiKeyStatus[whisperProvider] ? '✓ Saved' : 'Not set'}
          </Badge>
        </Label>
        <InfoTip label={`API key for ${providerLabel}`} description={helpText} />
      </div>
      <div className="flex items-center gap-2">
        <Input
          id="apiKey"
          type={showKey ? 'text' : 'password'}
          value={apiKey}
          onChange={(e) => setApiKey(e.target.value)}
          placeholder={
            apiKeyStatus[whisperProvider]
              ? shared
                ? '•••••••• (saved for transcription and cleanup)'
                : '•••••••• (saved, enter new to overwrite)'
              : 'sk-... / gsk_...'
          }
          className="flex-1 font-mono text-sm"
        />
        <Button type="button" variant="outline" size="sm" onClick={() => setShowKey((v) => !v)}>
          {showKey ? 'Hide' : 'Show'}
        </Button>
      </div>
      <div className="flex items-center gap-2">
        <Button type="button" variant="outline" size="sm" onClick={handleApiKeySave} disabled={!apiKey.trim()}>
          Save key
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={async () => {
            await invoke('set_api_key', { provider: whisperProvider, key: '' })
            setApiKey('')
            setApiKeyStatus((prev) => ({ ...prev, [whisperProvider]: false }))
          }}
        >
          Delete
        </Button>
      </div>
    </div>
  )
}

