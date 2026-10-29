'use client'

import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import { Check, Eye, EyeOff, KeyRound, LoaderCircle } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from '@/components/ui/input-group'
import { Label } from '@/components/ui/label'
import { useTauriSubscription } from '@/hooks/use-tauri-subscription'
import {
  getLlmKeyStatus,
  isTauri,
  listenProviderKeyChanged,
  setLlmKey,
  testLlmCleanup,
} from '@/lib/tauri'
import type { LlmProviderOption } from '@/lib/tauri'
import { InfoTip } from '@/components/shared/info-tip'
import { isSharedKeyProvider } from '../shared/provider-keys'
import { LLM_PROVIDER_OPTIONS, type LlmKeyStatus } from './options'

type KeyStatus = 'checking' | 'saved' | 'missing' | 'unavailable'
type Verification = 'untested' | 'testing' | 'verified' | 'failed'
type PendingAction = 'save' | 'remove' | 'test' | null
type FocusTarget = 'input' | 'replace' | 'remove' | 'confirm-remove' | 'test'

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

function statusLabel(
  status: KeyStatus,
  verification: Verification,
  editing: boolean,
  statusError: boolean,
): string {
  if (status === 'unavailable') return 'Desktop app only'
  if (status === 'checking') return 'Checking…'
  if (status === 'missing') return statusError ? 'Check failed' : 'Not set'
  if (editing) return 'Editing'
  if (verification === 'testing') return 'Testing…'
  if (verification === 'verified') return 'Verified'
  if (verification === 'failed') return 'Test failed'
  return 'Saved'
}

export function ApiKeySection({
  provider,
  model,
  baseUrl,
  prompt,
  maxTokens,
  temperature,
  onStatusChange,
}: {
  provider: LlmProviderOption
  model: string
  baseUrl: string
  prompt: string
  maxTokens: number
  temperature: number
  onStatusChange?: (status: LlmKeyStatus) => void
}) {
  const desktop = isTauri()
  const providerOption = LLM_PROVIDER_OPTIONS.find(
    (option) => option.value === provider,
  )
  const providerLabel = providerOption?.label ?? provider
  const shared = isSharedKeyProvider(provider)
  const fieldId = useId()
  const warningId = useId()
  const errorId = useId()

  const [hasKey, setHasKey] = useState(false)
  const [checking, setChecking] = useState(desktop)
  const [apiKey, setApiKey] = useState('')
  const [editing, setEditing] = useState(false)
  const [showKey, setShowKey] = useState(false)
  const [pending, setPending] = useState<PendingAction>(null)
  const [error, setError] = useState<string | null>(null)
  const [statusError, setStatusError] = useState<string | null>(null)
  const [copyError, setCopyError] = useState<string | null>(null)
  const [verification, setVerification] = useState<Verification>('untested')
  const [testedConfigKey, setTestedConfigKey] = useState<string | null>(null)
  const [confirmingRemove, setConfirmingRemove] = useState(false)
  const [lastFour, setLastFour] = useState<string | null>(null)
  const [copied, setCopied] = useState(false)
  const [focusRequest, setFocusRequest] = useState<{
    target: FocusTarget
    id: number
  } | null>(null)

  const inputRef = useRef<HTMLInputElement>(null)
  const replaceRef = useRef<HTMLButtonElement>(null)
  const removeRef = useRef<HTMLButtonElement>(null)
  const confirmRemoveRef = useRef<HTMLButtonElement>(null)
  const testRef = useRef<HTMLButtonElement>(null)
  const providerRef = useRef(provider)
  const keyEventVersion = useRef(0)

  useEffect(() => {
    providerRef.current = provider
  }, [provider])

  useTauriSubscription((isCancelled) =>
    listenProviderKeyChanged(
      ({ provider: changedProvider, hasKey: nextHasKey, lastFour: nextLastFour }) => {
        if (isCancelled() || changedProvider !== providerRef.current) return

        keyEventVersion.current += 1
        setStatusError(null)
        setError(null)
        setHasKey(nextHasKey)
        setLastFour(nextHasKey ? (nextLastFour ?? null) : null)
        setVerification('untested')
        setTestedConfigKey(null)
        if (nextHasKey) return

        setEditing(false)
        setApiKey('')
        setShowKey(false)
        setConfirmingRemove(false)
      },
    ),
  )

  useEffect(() => {
    if (!desktop) return

    let cancelled = false
    const requestVersion = keyEventVersion.current
    void getLlmKeyStatus(provider)
      .then((keyStatus) => {
        if (cancelled || keyEventVersion.current !== requestVersion) return
        setStatusError(null)
        setHasKey(keyStatus.hasKey)
        setLastFour(keyStatus.lastFour)
      })
      .catch((readError: unknown) => {
        if (cancelled || keyEventVersion.current !== requestVersion) return
        setStatusError(
          `Couldn't check the saved key. ${errorMessage(readError)}`,
        )
      })
      .finally(() => {
        if (!cancelled) setChecking(false)
      })

    return () => {
      cancelled = true
    }
  }, [desktop, provider])

  useEffect(() => {
    if (!focusRequest) return
    if (focusRequest.target === 'input') inputRef.current?.focus()
    if (focusRequest.target === 'replace') replaceRef.current?.focus()
    if (focusRequest.target === 'remove') removeRef.current?.focus()
    if (focusRequest.target === 'confirm-remove') {
      confirmRemoveRef.current?.focus()
    }
    if (focusRequest.target === 'test') testRef.current?.focus()
  }, [focusRequest])

  const requestFocus = (target: FocusTarget) => {
    setFocusRequest((previous) => ({
      target,
      id: (previous?.id ?? 0) + 1,
    }))
  }

  const testConfigKey = JSON.stringify([
    provider,
    model,
    baseUrl,
    prompt,
    maxTokens,
    temperature,
  ])
  const effectiveVerification: Verification =
    testedConfigKey === testConfigKey ? verification : 'untested'

  const resetVerification = () => {
    setTestedConfigKey(null)
    setVerification('untested')
  }

  const status: KeyStatus = !desktop
    ? 'unavailable'
    : checking
      ? 'checking'
      : hasKey
        ? 'saved'
        : 'missing'
  const busy = pending !== null
  const showForm =
    desktop &&
    status !== 'checking' &&
    status !== 'unavailable' &&
    (!hasKey || editing) &&
    pending === null
  const trimmedKey = apiKey.trim()
  const expectedPrefix = providerOption?.keyPrefix
  const formatWarning =
    showForm &&
    expectedPrefix &&
    trimmedKey.length >= expectedPrefix.length &&
    !trimmedKey.startsWith(expectedPrefix)
      ? `${providerLabel} keys usually start with ${expectedPrefix}. Check for a copy error before saving.`
      : null
  const hint = !desktop
    ? 'Key storage is available in the desktop app. The browser preview cannot read or save API keys.'
    : shared
      ? 'Shared with transcription when the same provider is selected. Stored in Windows Credential Manager; deleting it affects both. Never in settings.json or logs.'
      : 'Stored in Windows Credential Manager. Never in settings.json or logs.'
  const docsUrl = providerOption?.keyDocsUrl
  const fieldLabel = editing
    ? `Replace API key for ${providerLabel}`
    : `API key for ${providerLabel}`

  useEffect(() => {
    onStatusChange?.(statusError ? 'error' : status)
  }, [onStatusChange, status, statusError])

  const handleSave = async () => {
    const key = apiKey.trim()
    if (!key || pending) return

    const targetProvider = provider
    setPending('save')
    setError(null)
    setShowKey(false)
    let succeeded = false

    try {
      await setLlmKey(targetProvider, key)
      if (providerRef.current !== targetProvider) return

      setStatusError(null)
      setHasKey(true)
      setLastFour(key.length >= 8 ? key.slice(-4) : null)
      setApiKey('')
      setShowKey(false)
      setEditing(false)
      resetVerification()
      succeeded = true
    } catch (saveError) {
      if (providerRef.current === targetProvider) {
        setError(errorMessage(saveError))
      }
    } finally {
      if (providerRef.current === targetProvider) {
        setPending(null)
        requestFocus(succeeded ? 'replace' : 'input')
      }
    }
  }

  const handleRemove = async () => {
    if (pending) return

    const targetProvider = provider
    setPending('remove')
    setError(null)
    let succeeded = false

    try {
      await setLlmKey(targetProvider, '')
      if (providerRef.current !== targetProvider) return

      setStatusError(null)
      setHasKey(false)
      setLastFour(null)
      setApiKey('')
      setShowKey(false)
      setEditing(false)
      setConfirmingRemove(false)
      resetVerification()
      succeeded = true
    } catch (removeError) {
      if (providerRef.current === targetProvider) {
        setError(errorMessage(removeError))
      }
    } finally {
      if (providerRef.current === targetProvider) {
        setPending(null)
        requestFocus(succeeded ? 'input' : 'confirm-remove')
      }
    }
  }

  const handleTest = async () => {
    if (!hasKey || pending) return

    const targetProvider = provider
    setPending('test')
    setError(null)
    setTestedConfigKey(testConfigKey)
    setVerification('testing')

    try {
      await testLlmCleanup({
        provider: targetProvider,
        model,
        baseUrl,
        prompt,
        maxTokens,
        temperature,
      })
      if (providerRef.current !== targetProvider) return
      setVerification('verified')
    } catch (testError) {
      if (providerRef.current === targetProvider) {
        setVerification('failed')
        setError(errorMessage(testError))
      }
    } finally {
      if (providerRef.current === targetProvider) {
        setPending(null)
        requestFocus('test')
      }
    }
  }

  const startEditing = () => {
    if (pending) return
    setEditing(true)
    setApiKey('')
    setShowKey(false)
    setError(null)
    resetVerification()
    requestFocus('input')
  }

  const cancelEditing = () => {
    if (pending) return
    setEditing(false)
    setApiKey('')
    setShowKey(false)
    setError(null)
    resetVerification()
    requestFocus('replace')
  }

  const startRemove = () => {
    if (pending) return
    setConfirmingRemove(true)
    setError(null)
    resetVerification()
    requestFocus('confirm-remove')
  }

  const cancelRemove = () => {
    if (pending) return
    setConfirmingRemove(false)
    setError(null)
    resetVerification()
    requestFocus('remove')
  }

  const handleCopyDocsUrl = async () => {
    if (!docsUrl) return
    try {
      await navigator.clipboard.writeText(docsUrl)
      setCopyError(null)
      setCopied(true)
    } catch {
      setCopied(false)
      setCopyError(`Couldn't copy the link. Open ${docsUrl} in a browser.`)
    }
  }

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'Escape' || pending) return

    if (confirmingRemove) {
      event.preventDefault()
      event.stopPropagation()
      cancelRemove()
      return
    }

    if (editing) {
      event.preventDefault()
      event.stopPropagation()
      cancelEditing()
      return
    }

    if (apiKey) {
      event.preventDefault()
      event.stopPropagation()
      setApiKey('')
      setShowKey(false)
      setError(null)
      requestFocus('input')
    }
  }

  return (
    <div
      className="grid gap-2 rounded-lg border p-3"
      aria-busy={busy}
      onKeyDown={handleKeyDown}
    >
      <div className="flex flex-wrap items-center gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <KeyRound className="size-4 shrink-0 text-muted-foreground" aria-hidden />
          {showForm ? (
            <Label htmlFor={fieldId}>{fieldLabel}</Label>
          ) : (
            <span className="text-sm font-medium">{fieldLabel}</span>
          )}
          <Badge
            variant={
              editing
                ? 'outline'
                : effectiveVerification === 'failed'
                  ? 'destructive'
                  : status === 'saved'
                    ? 'secondary'
                    : status === 'missing' && statusError
                      ? 'destructive'
                      : 'outline'
            }
            aria-live="polite"
          >
            {!editing &&
              effectiveVerification === 'verified' &&
              status === 'saved' && <Check aria-hidden />}
            {statusLabel(
              status,
              effectiveVerification,
              editing,
              statusError !== null,
            )}
          </Badge>
        </div>
        <InfoTip label={`API key for ${providerLabel}`} description={hint} />
      </div>

      {status === 'checking' && (
        <div
          role="status"
          className="flex h-8 items-center gap-2 rounded-lg border border-dashed px-2.5 text-sm text-muted-foreground"
        >
          <LoaderCircle className="size-3.5 animate-spin" aria-hidden />
          Checking for a saved key…
        </div>
      )}

      {statusError && (
        <p role="alert" className="text-xs break-words text-destructive">
          {statusError}
        </p>
      )}

      {showForm && (
        <form
          className="grid gap-2"
          onSubmit={(event) => {
            event.preventDefault()
            void handleSave()
          }}
        >
          <InputGroup>
            <InputGroupInput
              ref={inputRef}
              id={fieldId}
              type={showKey ? 'text' : 'password'}
              value={apiKey}
              onChange={(event) => {
                const next = event.target.value
                setApiKey(next)
                if (!next) setShowKey(false)
                setError(null)
              }}
              placeholder={
                editing
                  ? 'Enter a new key to replace the saved one'
                  : providerOption?.keyPlaceholder ??
                    'Paste the provider API key'
              }
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              aria-invalid={error ? true : undefined}
              aria-describedby={
                [formatWarning ? warningId : null, error ? errorId : null]
                  .filter(Boolean)
                  .join(' ') || undefined
              }
              className="font-mono"
            />
            {apiKey.length > 0 && (
              <InputGroupAddon align="inline-end" className="py-0 pr-1">
                <InputGroupButton
                  type="button"
                  size="icon-sm"
                  aria-label={showKey ? 'Hide API key' : 'Show API key'}
                  aria-pressed={showKey}
                  title={showKey ? 'Hide API key' : 'Show API key'}
                  onClick={() => setShowKey((visible) => !visible)}
                >
                  {showKey ? <EyeOff aria-hidden /> : <Eye aria-hidden />}
                </InputGroupButton>
              </InputGroupAddon>
            )}
          </InputGroup>

          {(trimmedKey.length > 0 || hasKey) && (
            <div className="flex flex-wrap items-center gap-2">
              {trimmedKey.length > 0 && (
                <Button type="submit" size="sm">
                  {editing ? 'Replace key' : 'Save key'}
                </Button>
              )}
              {hasKey && (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={cancelEditing}
                >
                  Cancel
                </Button>
              )}
            </div>
          )}
        </form>
      )}

      {pending === 'save' && (
        <div
          role="status"
          className="flex h-8 items-center gap-2 rounded-lg border border-dashed px-2.5 text-sm text-muted-foreground"
        >
          <LoaderCircle className="size-3.5 animate-spin" aria-hidden />
          Saving key…
        </div>
      )}

      {status === 'saved' && !editing && (
        <>
          <div className="flex h-8 items-center rounded-lg border bg-muted/30 px-2.5">
            <span
              className="font-mono text-sm tracking-widest text-foreground"
              aria-hidden
            >
              ••••••••
            </span>
            {lastFour && (
              <span
                className="ml-2 font-mono text-xs text-foreground/80"
                aria-hidden
              >
                ending in {lastFour}
              </span>
            )}
            <span className="sr-only">
              {lastFour
                ? `Saved API key ending in ${lastFour}`
                : 'Saved API key'}
            </span>
          </div>

          {pending === null && !confirmingRemove && (
            <div className="flex flex-wrap items-center gap-2">
              <Button
                ref={testRef}
                type="button"
                variant="outline"
                size="sm"
                onClick={() => void handleTest()}
              >
                {effectiveVerification === 'verified' ||
                effectiveVerification === 'failed'
                  ? 'Test again'
                  : 'Test cleanup'}
              </Button>
              <Button
                ref={replaceRef}
                type="button"
                variant="ghost"
                size="sm"
                onClick={startEditing}
              >
                Replace key
              </Button>
              <Button
                ref={removeRef}
                type="button"
                variant="ghost"
                size="sm"
                className="text-destructive hover:bg-destructive/10 hover:text-destructive focus-visible:border-destructive/40 focus-visible:ring-destructive/20"
                onClick={startRemove}
              >
                Remove key
              </Button>
            </div>
          )}

          {pending === 'test' && (
            <div
              role="status"
              className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground"
            >
              <LoaderCircle className="size-3.5 animate-spin" aria-hidden />
              Testing cleanup with the saved key…
            </div>
          )}

          {confirmingRemove && (
            <div
              role="group"
              aria-label="Confirm key removal"
              className="grid gap-2 rounded-lg border border-destructive/30 bg-destructive/5 p-2.5"
            >
              <p role="alert" className="text-xs text-destructive">
                {shared
                  ? 'Remove the saved key? Cleanup and transcription will stop working until you add it again.'
                  : 'Remove the saved key? Cleanup will stop working until you add it again.'}
              </p>
              <div className="flex flex-wrap items-center gap-2">
                {pending === 'remove' ? (
                  <span
                    role="status"
                    className="inline-flex items-center gap-1.5 text-xs text-muted-foreground"
                  >
                    <LoaderCircle
                      className="size-3.5 animate-spin"
                      aria-hidden
                    />
                    Removing…
                  </span>
                ) : (
                  <>
                    <Button
                      ref={confirmRemoveRef}
                      type="button"
                      variant="destructive"
                      size="sm"
                      onClick={() => void handleRemove()}
                    >
                      Yes, remove key
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      onClick={cancelRemove}
                    >
                      Cancel
                    </Button>
                  </>
                )}
              </div>
            </div>
          )}

          {effectiveVerification === 'verified' && (
            <p
              role="status"
              className="flex items-center gap-1.5 text-xs text-muted-foreground"
            >
              <Check className="size-3.5" aria-hidden />
              Cleanup test passed with the current settings.
            </p>
          )}
        </>
      )}

      {formatWarning && (
        <p
          id={warningId}
          className="text-xs text-amber-700 dark:text-amber-400"
        >
          {formatWarning}
        </p>
      )}

      {error && (
        <p
          id={errorId}
          role="alert"
          className="text-xs break-words text-destructive"
        >
          {error}
        </p>
      )}

      {docsUrl && (
        <div className="text-right text-xs">
          {desktop ? (
            <>
              <Button
                type="button"
                variant="link"
                size="xs"
                className="h-auto min-h-6 whitespace-normal px-0 py-1 text-left text-xs"
                onClick={() => void handleCopyDocsUrl()}
              >
                {copied
                  ? 'Key page link copied'
                  : `Copy ${providerLabel} key page link`}
              </Button>
              <span className="sr-only" role="status">
                {copied ? 'Key page link copied' : ''}
              </span>
              {copyError && (
                <p
                  role="alert"
                  className="mt-1 break-words text-left text-destructive"
                >
                  {copyError}
                </p>
              )}
            </>
          ) : (
            <a
              href={docsUrl}
              target="_blank"
              rel="noreferrer"
              className="inline-block min-h-6 rounded-sm py-1 font-medium text-foreground underline underline-offset-4 hover:text-primary focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none"
            >
              Open {providerLabel} key page
            </a>
          )}
        </div>
      )}
    </div>
  )
}
