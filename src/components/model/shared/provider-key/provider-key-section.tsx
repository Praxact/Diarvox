'use client'

import { useEffect, useId, useRef, useState, type RefObject } from 'react'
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
import { InfoTip } from '@/components/shared/info-tip'
import type {
  ProviderKeySectionModel,
  ProviderKeyStatus,
  ProviderKeyVerification,
} from './types'

function statusLabel(
  status: ProviderKeyStatus,
  verification: ProviderKeyVerification,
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

function badgeVariant(section: ProviderKeySectionModel) {
  if (section.editing) return 'outline'
  if (section.verification === 'failed') return 'destructive'
  if (section.status === 'saved') return 'secondary'
  if (section.status === 'missing' && section.statusError) return 'destructive'
  return 'outline'
}

function ProviderKeyHeader({
  section,
  fieldId,
  fieldLabel,
  showForm,
}: {
  section: ProviderKeySectionModel
  fieldId: string
  fieldLabel: string
  showForm: boolean
}) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <KeyRound className="size-4 shrink-0 text-muted-foreground" aria-hidden />
        {showForm ? (
          <Label htmlFor={fieldId}>{fieldLabel}</Label>
        ) : (
          <span className="text-sm font-medium">{fieldLabel}</span>
        )}
        <Badge variant={badgeVariant(section)} aria-live="polite">
          {!section.editing &&
            section.verification === 'verified' &&
            section.status === 'saved' && <Check aria-hidden />}
          {statusLabel(
            section.status,
            section.verification,
            section.editing,
            section.statusError !== null,
          )}
        </Badge>
      </div>
      <InfoTip
        label={`API key for ${section.providerLabel}`}
        description={section.hint}
      />
    </div>
  )
}

function ProviderKeyVisibilityButton({
  section,
}: {
  section: ProviderKeySectionModel
}) {
  return (
    <InputGroupAddon align="inline-end" className="py-0 pr-1">
      <InputGroupButton
        type="button"
        size="icon-sm"
        aria-label={section.showKey ? 'Hide API key' : 'Show API key'}
        aria-pressed={section.showKey}
        title={section.showKey ? 'Hide API key' : 'Show API key'}
        onClick={section.toggleShowKey}
      >
        {section.showKey ? <EyeOff aria-hidden /> : <Eye aria-hidden />}
      </InputGroupButton>
    </InputGroupAddon>
  )
}

function ProviderKeyInput({
  section,
  fieldId,
  inputRef,
  formatWarning,
  warningId,
  errorId,
}: {
  section: ProviderKeySectionModel
  fieldId: string
  inputRef: RefObject<HTMLInputElement | null>
  formatWarning: string | null
  warningId: string
  errorId: string
}) {
  const placeholder = section.editing
    ? 'Enter a new key to replace the saved one'
    : section.providerOption?.keyPlaceholder ?? 'Paste the provider API key'
  const describedBy =
    [formatWarning ? warningId : null, section.error ? errorId : null]
      .filter(Boolean)
      .join(' ') || undefined

  return (
    <InputGroup>
      <InputGroupInput
        ref={inputRef}
        id={fieldId}
        type={section.showKey ? 'text' : 'password'}
        value={section.apiKey}
        onChange={(event) => section.handleApiKeyChange(event.target.value)}
        placeholder={placeholder}
        autoComplete="off"
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
        aria-invalid={section.error ? true : undefined}
        aria-describedby={describedBy}
        className="font-mono"
      />
      {section.apiKey.length > 0 && (
        <ProviderKeyVisibilityButton section={section} />
      )}
    </InputGroup>
  )
}

function ProviderKeyFormActions({
  section,
  trimmedKey,
}: {
  section: ProviderKeySectionModel
  trimmedKey: string
}) {
  const canSave = trimmedKey.length > 0
  if (!canSave && !section.hasKey) return null

  return (
    <div className="flex flex-wrap items-center gap-2">
      {canSave && (
        <Button type="submit" size="sm">
          {section.editing ? 'Replace key' : 'Save key'}
        </Button>
      )}
      {section.hasKey && (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={section.cancelEditing}
        >
          Cancel
        </Button>
      )}
    </div>
  )
}

function ProviderKeyForm({
  section,
  fieldId,
  inputRef,
  trimmedKey,
  formatWarning,
  warningId,
  errorId,
}: {
  section: ProviderKeySectionModel
  fieldId: string
  inputRef: RefObject<HTMLInputElement | null>
  trimmedKey: string
  formatWarning: string | null
  warningId: string
  errorId: string
}) {
  return (
    <form
      className="grid gap-2"
      onSubmit={(event) => {
        event.preventDefault()
        void section.handleSave()
      }}
    >
      <ProviderKeyInput
        section={section}
        fieldId={fieldId}
        inputRef={inputRef}
        formatWarning={formatWarning}
        warningId={warningId}
        errorId={errorId}
      />
      <ProviderKeyFormActions section={section} trimmedKey={trimmedKey} />
    </form>
  )
}

function ProviderKeySavedState({
  section,
  testRef,
  replaceRef,
  removeRef,
  confirmRemoveRef,
}: {
  section: ProviderKeySectionModel
  testRef: RefObject<HTMLButtonElement | null>
  replaceRef: RefObject<HTMLButtonElement | null>
  removeRef: RefObject<HTMLButtonElement | null>
  confirmRemoveRef: RefObject<HTMLButtonElement | null>
}) {
  const testButtonLabel =
    section.verification === 'verified' || section.verification === 'failed'
      ? 'Test again'
      : section.testLabel

  return (
    <>
      <div className="flex h-8 items-center rounded-lg border bg-muted/30 px-2.5">
        <span
          className="font-mono text-sm tracking-widest text-foreground"
          aria-hidden
        >
          ••••••••
        </span>
        {section.lastFour && (
          <span
            className="ml-2 font-mono text-xs text-foreground/80"
            aria-hidden
          >
            ending in {section.lastFour}
          </span>
        )}
        <span className="sr-only">
          {section.lastFour
            ? `Saved API key ending in ${section.lastFour}`
            : 'Saved API key'}
        </span>
      </div>

      {section.pending === null && !section.confirmingRemove && (
        <div className="flex flex-wrap items-center gap-2">
          <Button
            ref={testRef}
            type="button"
            variant="outline"
            size="sm"
            onClick={() => void section.handleTest()}
          >
            {testButtonLabel}
          </Button>
          <Button
            ref={replaceRef}
            type="button"
            variant="ghost"
            size="sm"
            onClick={section.startEditing}
          >
            Replace key
          </Button>
          <Button
            ref={removeRef}
            type="button"
            variant="ghost"
            size="sm"
            className="text-destructive hover:bg-destructive/10 hover:text-destructive focus-visible:border-destructive/40 focus-visible:ring-destructive/20"
            onClick={section.startRemove}
          >
            Remove key
          </Button>
        </div>
      )}

      {section.pending === 'test' && (
        <div
          role="status"
          className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground"
        >
          <LoaderCircle className="size-3.5 animate-spin" aria-hidden />
          {section.testPendingLabel}
        </div>
      )}

      {section.confirmingRemove && (
        <div
          role="group"
          aria-label="Confirm key removal"
          className="grid gap-2 rounded-lg border border-destructive/30 bg-destructive/5 p-2.5"
        >
          <p role="alert" className="text-xs text-destructive">
            {section.removeWarning}
          </p>
          <div className="flex flex-wrap items-center gap-2">
            {section.pending === 'remove' ? (
              <span
                role="status"
                className="inline-flex items-center gap-1.5 text-xs text-muted-foreground"
              >
                <LoaderCircle className="size-3.5 animate-spin" aria-hidden />
                Removing…
              </span>
            ) : (
              <>
                <Button
                  ref={confirmRemoveRef}
                  type="button"
                  variant="destructive"
                  size="sm"
                  onClick={() => void section.handleRemove()}
                >
                  Yes, remove key
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={section.cancelRemove}
                >
                  Cancel
                </Button>
              </>
            )}
          </div>
        </div>
      )}

      {section.verification === 'verified' && (
        <p
          role="status"
          className="flex items-center gap-1.5 text-xs text-muted-foreground"
        >
          <Check className="size-3.5" aria-hidden />
          {section.testSuccessMessage}
        </p>
      )}
    </>
  )
}

function ProviderKeyDocs({
  desktop,
  docsUrl,
  providerLabel,
}: {
  desktop: boolean
  docsUrl: string
  providerLabel: string
}) {
  const [copied, setCopied] = useState(false)
  const [copyError, setCopyError] = useState<string | null>(null)

  const handleCopyDocsUrl = async () => {
    try {
      await navigator.clipboard.writeText(docsUrl)
      setCopyError(null)
      setCopied(true)
    } catch {
      setCopied(false)
      setCopyError(`Couldn't copy the link. Open ${docsUrl} in a browser.`)
    }
  }

  return (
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
  )
}

function ProviderKeyMessages({
  section,
  formatWarning,
  warningId,
  errorId,
}: {
  section: ProviderKeySectionModel
  formatWarning: string | null
  warningId: string
  errorId: string
}) {
  const docsUrl = section.providerOption?.keyDocsUrl

  return (
    <>
      {formatWarning && (
        <p
          id={warningId}
          className="text-xs text-amber-700 dark:text-amber-400"
        >
          {formatWarning}
        </p>
      )}

      {section.error && (
        <p
          id={errorId}
          role="alert"
          className="text-xs break-words text-destructive"
        >
          {section.error}
        </p>
      )}

      {docsUrl && (
        <ProviderKeyDocs
          desktop={section.desktop}
          docsUrl={docsUrl}
          providerLabel={section.providerLabel}
        />
      )}
    </>
  )
}

function shouldShowForm(section: ProviderKeySectionModel): boolean {
  if (!section.desktop) return false
  if (section.status === 'checking' || section.status === 'unavailable') {
    return false
  }
  if (section.pending !== null) return false
  return !section.hasKey || section.editing
}

function getFormatWarning(
  section: ProviderKeySectionModel,
  trimmedKey: string,
  showForm: boolean,
): string | null {
  if (!showForm) return null
  const expectedPrefix = section.providerOption?.keyPrefix
  if (!expectedPrefix) return null
  if (trimmedKey.length < expectedPrefix.length) return null
  if (trimmedKey.startsWith(expectedPrefix)) return null
  return `${section.providerLabel} keys usually start with ${expectedPrefix}. Check for a copy error before saving.`
}

function getFieldLabel(section: ProviderKeySectionModel): string {
  return section.editing
    ? `Replace API key for ${section.providerLabel}`
    : `API key for ${section.providerLabel}`
}

function ProviderKeyCheckingStatus({
  status,
}: {
  status: ProviderKeyStatus
}) {
  if (status !== 'checking') return null

  return (
    <div
      role="status"
      className="flex h-8 items-center gap-2 rounded-lg border border-dashed px-2.5 text-sm text-muted-foreground"
    >
      <LoaderCircle className="size-3.5 animate-spin" aria-hidden />
      Checking for a saved key…
    </div>
  )
}

function ProviderKeySavingStatus({
  pending,
}: {
  pending: ProviderKeySectionModel['pending']
}) {
  if (pending !== 'save') return null

  return (
    <div
      role="status"
      className="flex h-8 items-center gap-2 rounded-lg border border-dashed px-2.5 text-sm text-muted-foreground"
    >
      <LoaderCircle className="size-3.5 animate-spin" aria-hidden />
      Saving key…
    </div>
  )
}

export function ProviderKeySection({
  section,
}: {
  section: ProviderKeySectionModel
}) {
  const fieldId = useId()
  const warningId = useId()
  const errorId = useId()
  const inputRef = useRef<HTMLInputElement>(null)
  const replaceRef = useRef<HTMLButtonElement>(null)
  const removeRef = useRef<HTMLButtonElement>(null)
  const confirmRemoveRef = useRef<HTMLButtonElement>(null)
  const testRef = useRef<HTMLButtonElement>(null)

  useEffect(() => {
    const target = section.focusRequest?.target
    if (!target) return
    const refs = {
      input: inputRef,
      replace: replaceRef,
      remove: removeRef,
      'confirm-remove': confirmRemoveRef,
      test: testRef,
    }
    refs[target].current?.focus()
  }, [section.focusRequest])

  const trimmedKey = section.apiKey.trim()
  const showForm = shouldShowForm(section)
  const formatWarning = getFormatWarning(section, trimmedKey, showForm)
  const fieldLabel = getFieldLabel(section)

  return (
    <div
      className="grid gap-2 rounded-lg border p-3"
      aria-busy={section.pending !== null}
      onKeyDown={section.handleKeyDown}
    >
      <ProviderKeyHeader
        section={section}
        fieldId={fieldId}
        fieldLabel={fieldLabel}
        showForm={showForm}
      />

      <ProviderKeyCheckingStatus status={section.status} />

      {section.statusError && (
        <p role="alert" className="text-xs break-words text-destructive">
          {section.statusError}
        </p>
      )}

      {showForm && (
        <ProviderKeyForm
          section={section}
          fieldId={fieldId}
          inputRef={inputRef}
          trimmedKey={trimmedKey}
          formatWarning={formatWarning}
          warningId={warningId}
          errorId={errorId}
        />
      )}

      <ProviderKeySavingStatus pending={section.pending} />

      {section.status === 'saved' && !section.editing && (
        <ProviderKeySavedState
          section={section}
          testRef={testRef}
          replaceRef={replaceRef}
          removeRef={removeRef}
          confirmRemoveRef={confirmRemoveRef}
        />
      )}

      <ProviderKeyMessages
        section={section}
        formatWarning={formatWarning}
        warningId={warningId}
        errorId={errorId}
      />
    </div>
  )
}
