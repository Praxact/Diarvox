'use client'

import { useEffect, useState } from 'react'
import { KeyRound } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { getLlmKeyStatus, isTauri, setLlmKey } from '@/lib/tauri'
import type { LlmProviderOption } from '@/lib/tauri'
import { InfoTip } from '../shared/info-tip'
import { isSharedKeyProvider } from '../shared/provider-keys'
import { isLocalProvider, providerLabel, type LlmKeyStatus } from './options'

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

function statusLabel(status: LlmKeyStatus): string {
  if (status === 'saved') return 'Saved'
  if (status === 'checking') return 'Checking…'
  if (status === 'unavailable') return 'Desktop app only'
  return 'Not set'
}

export function ApiKeySection({
  provider,
  status,
  onStatusChange,
}: {
  provider: LlmProviderOption
  status: LlmKeyStatus
  onStatusChange: (provider: LlmProviderOption, status: LlmKeyStatus) => void
}) {
  const desktop = isTauri()
  const [apiKey, setApiKey] = useState('')
  const [showKey, setShowKey] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!desktop) {
      onStatusChange(provider, 'unavailable')
      return
    }
    let cancelled = false
    onStatusChange(provider, 'checking')
    void getLlmKeyStatus(provider)
      .then((hasKey) => {
        if (!cancelled) onStatusChange(provider, hasKey ? 'saved' : 'missing')
      })
      .catch(() => {
        if (!cancelled) onStatusChange(provider, 'unavailable')
      })
    return () => {
      cancelled = true
    }
  }, [desktop, provider, onStatusChange])

  const handleSave = async () => {
    if (!desktop) {
      setError('Key storage is available in the desktop app.')
      return
    }
    setBusy(true)
    setError(null)
    try {
      await setLlmKey(provider, apiKey)
      onStatusChange(provider, apiKey.trim() ? 'saved' : 'missing')
      setApiKey('')
    } catch (saveError) {
      setError(errorMessage(saveError))
    } finally {
      setBusy(false)
    }
  }

  const handleDelete = async () => {
    if (!desktop) {
      setError('Key storage is available in the desktop app.')
      return
    }
    setBusy(true)
    setError(null)
    try {
      await setLlmKey(provider, '')
      onStatusChange(provider, 'missing')
      setApiKey('')
    } catch (deleteError) {
      setError(errorMessage(deleteError))
    } finally {
      setBusy(false)
    }
  }

  const local = isLocalProvider(provider)
  const shared = isSharedKeyProvider(provider)
  const hint =
    status === 'unavailable'
      ? 'Key storage is available in the desktop app. The browser preview cannot read or save API keys.'
      : shared
        ? 'Shared with transcription when the same provider is selected. Stored in Windows Credential Manager; deleting it affects both. Never in settings.json or logs.'
        : 'Stored in Windows Credential Manager. Never in settings.json or logs.'

  return (
    <div className="grid gap-2 rounded-lg border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor="llmApiKey" className="flex flex-wrap items-center gap-2">
          <KeyRound className="size-4 text-muted-foreground" />
          API key for {providerLabel(provider)} {local ? '(optional)' : '(required)'}
          <Badge variant={status === 'saved' ? 'secondary' : 'outline'} className="text-xs">
            {statusLabel(status)}
          </Badge>
        </Label>
        <InfoTip label={`API key for ${providerLabel(provider)}`} description={hint} />
      </div>
      <div className="flex items-center gap-2">
        <Input
          id="llmApiKey"
          type={showKey ? 'text' : 'password'}
          value={apiKey}
          onChange={(event) => {
            setApiKey(event.target.value)
            setError(null)
          }}
          placeholder={
            status === 'saved'
              ? shared
                ? '•••••••• (saved for transcription and cleanup)'
                : '•••••••• (saved, enter a new key to overwrite)'
              : 'Paste the provider API key'
          }
          autoComplete="off"
          spellCheck={false}
          disabled={!desktop || busy}
          aria-invalid={error ? true : undefined}
          aria-describedby="llmApiKey-hint"
          className="flex-1 font-mono text-sm"
        />
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!desktop || busy}
          onClick={() => setShowKey((visible) => !visible)}
        >
          {showKey ? 'Hide' : 'Show'}
        </Button>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button type="button" variant="outline" size="sm" disabled={!desktop || busy} onClick={() => void handleSave()}>
          Save key
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={!desktop || busy || status !== 'saved'}
          onClick={() => void handleDelete()}
        >
          Delete
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
      <p id="llmApiKey-hint" className="sr-only">
        {hint}
      </p>
    </div>
  )
}
