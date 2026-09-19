"use client"

import { useEffect, useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { WHISPER_PROVIDER_OPTIONS } from './options'

export function ApiKeySection({ whisperProvider }: { whisperProvider: string }) {
  const [apiKey, setApiKey] = useState('')
  const [apiKeyStatus, setApiKeyStatus] = useState<Record<string, boolean>>({})
  const [showKey, setShowKey] = useState(false)

  useEffect(() => {
    let cancelled = false
    ;(async () => {
      if (whisperProvider === 'local') return
      try {
        const { invoke } = await import('@tauri-apps/api/core')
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
    try {
      const { invoke } = await import('@tauri-apps/api/core')
      await invoke('set_api_key', { provider: whisperProvider, key: apiKey })
      setApiKeyStatus((prev) => ({ ...prev, [whisperProvider]: apiKey.length > 0 }))
      setApiKey('')
    } catch (e) {
      console.error('set_api_key failed', e)
    }
  }

  return (
    <div className="grid gap-2 rounded-lg border p-3">
      <Label htmlFor="apiKey" className="flex items-center gap-2">
        API key for {WHISPER_PROVIDER_OPTIONS.find((o) => o.value === whisperProvider)?.label}
        <Badge variant={apiKeyStatus[whisperProvider] ? 'secondary' : 'outline'} className="text-xs">
          {apiKeyStatus[whisperProvider] ? '✓ Saved' : 'Not set'}
        </Badge>
      </Label>
      <div className="flex items-center gap-2">
        <Input
          id="apiKey"
          type={showKey ? 'text' : 'password'}
          value={apiKey}
          onChange={(e) => setApiKey(e.target.value)}
          placeholder={apiKeyStatus[whisperProvider] ? '•••••••• (saved, enter new to overwrite)' : 'sk-... / gsk_...'}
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
            const { invoke } = await import('@tauri-apps/api/core')
            await invoke('set_api_key', { provider: whisperProvider, key: '' })
            setApiKey('')
            setApiKeyStatus((prev) => ({ ...prev, [whisperProvider]: false }))
          }}
        >
          Delete
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">Stored in OS keychain (Windows Credential Manager) — never in settings.json.</p>
    </div>
  )
}

export default ApiKeySection
