import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react'
import { useTauriSubscription } from '@/hooks/use-tauri-subscription'
import { isTauri, listenProviderKeyChanged } from '@/lib/tauri'
import type {
  ProviderKeyAdapter,
  ProviderKeyFocusTarget,
  ProviderKeyInfo,
  ProviderKeyPendingAction,
  ProviderKeySectionModel,
  ProviderKeyStatus,
  ProviderKeyVerification,
} from './types'

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

function useProviderKeyStatus({
  enabled,
  provider,
  readStatus,
}: {
  enabled: boolean
  provider: string
  readStatus: () => Promise<ProviderKeyInfo>
}) {
  const desktop = isTauri()
  const [state, setState] = useState<{
    provider: string
    hasKey: boolean
    checking: boolean
    lastFour: string | null
    error: string | null
  }>(() => ({
    provider,
    hasKey: false,
    checking: desktop,
    lastFour: null,
    error: null,
  }))
  const keyEventVersion = useRef(0)
  const readStatusEvent = useEffectEvent(readStatus)

  useEffect(() => {
    if (!enabled || !desktop) return

    let cancelled = false
    const requestVersion = keyEventVersion.current
    void readStatusEvent()
      .then((keyStatus) => {
        if (cancelled || keyEventVersion.current !== requestVersion) return
        setState({
          provider,
          hasKey: keyStatus.hasKey,
          checking: false,
          lastFour: keyStatus.lastFour,
          error: null,
        })
      })
      .catch((readError: unknown) => {
        if (cancelled || keyEventVersion.current !== requestVersion) return
        setState({
          provider,
          hasKey: false,
          checking: false,
          lastFour: null,
          error: `Couldn't check the saved key. ${errorMessage(readError)}`,
        })
      })

    return () => {
      cancelled = true
    }
  }, [desktop, enabled, provider])

  const current =
    state.provider === provider
      ? state
      : {
          provider,
          hasKey: false,
          checking: desktop,
          lastFour: null,
          error: null,
        }
  const checking = enabled && desktop && current.checking
  const status: ProviderKeyStatus =
    !desktop || !enabled
      ? 'unavailable'
      : checking
        ? 'checking'
        : current.hasKey
          ? 'saved'
          : 'missing'

  const applyExternalKeyChange = (info: ProviderKeyInfo) => {
    keyEventVersion.current += 1
    setState({
      provider,
      hasKey: info.hasKey,
      checking: false,
      lastFour: info.hasKey ? info.lastFour : null,
      error: null,
    })
  }

  const markSaved = (nextLastFour: string | null) => {
    setState({
      provider,
      hasKey: true,
      checking: false,
      lastFour: nextLastFour,
      error: null,
    })
  }

  const markRemoved = () => {
    setState({
      provider,
      hasKey: false,
      checking: false,
      lastFour: null,
      error: null,
    })
  }

  return {
    desktop,
    status,
    statusError: current.error,
    hasKey: current.hasKey,
    lastFour: current.lastFour,
    applyExternalKeyChange,
    markSaved,
    markRemoved,
  }
}

function useProviderKeyEvents({
  enabled,
  provider,
  onKeyChanged,
}: {
  enabled: boolean
  provider: string
  onKeyChanged: (info: ProviderKeyInfo) => void
}) {
  const providerRef = useRef(provider)

  useEffect(() => {
    providerRef.current = provider
  }, [provider])

  useTauriSubscription((isCancelled) =>
    listenProviderKeyChanged(
      ({ provider: changedProvider, hasKey, lastFour }) => {
        if (isCancelled() || !enabled || changedProvider !== providerRef.current)
          return
        onKeyChanged({
          hasKey,
          lastFour: hasKey ? (lastFour ?? null) : null,
        })
      },
    ),
  )
}

function useProviderKeyEditor({
  provider,
  hasKey,
  saveKey,
  removeKey,
  testKey,
  testConfigKey,
  onSaved,
  onRemoved,
}: {
  provider: string
  hasKey: boolean
  saveKey: (key: string) => Promise<void>
  removeKey: () => Promise<void>
  testKey: () => Promise<void>
  testConfigKey?: string
  onSaved: (lastFour: string | null) => void
  onRemoved: () => void
}) {
  const [apiKey, setApiKey] = useState('')
  const [editing, setEditing] = useState(false)
  const [showKey, setShowKey] = useState(false)
  const [pending, setPending] = useState<ProviderKeyPendingAction>(null)
  const [error, setError] = useState<string | null>(null)
  const [verification, setVerification] =
    useState<ProviderKeyVerification>('untested')
  const [testedConfigKey, setTestedConfigKey] = useState<string | null>(null)
  const [confirmingRemove, setConfirmingRemove] = useState(false)
  const [focusRequest, setFocusRequest] = useState<{
    target: ProviderKeyFocusTarget
    id: number
  } | null>(null)
  const providerRef = useRef(provider)

  useEffect(() => {
    providerRef.current = provider
  }, [provider])

  const requestFocus = (target: ProviderKeyFocusTarget) => {
    setFocusRequest((previous) => ({
      target,
      id: (previous?.id ?? 0) + 1,
    }))
  }

  const effectiveVerification: ProviderKeyVerification =
    testConfigKey === undefined || testedConfigKey === testConfigKey
      ? verification
      : 'untested'

  const resetVerification = () => {
    setTestedConfigKey(null)
    setVerification('untested')
  }

  const handleApiKeyChange = (value: string) => {
    setApiKey(value)
    if (!value) setShowKey(false)
    setError(null)
  }

  const toggleShowKey = () => {
    setShowKey((visible) => !visible)
  }

  const handleSave = async () => {
    const key = apiKey.trim()
    if (!key || pending) return

    const targetProvider = provider
    setPending('save')
    setError(null)
    setShowKey(false)
    let succeeded = false

    try {
      await saveKey(key)
      if (providerRef.current !== targetProvider) return

      setApiKey('')
      setShowKey(false)
      setEditing(false)
      resetVerification()
      onSaved(key.length >= 8 ? key.slice(-4) : null)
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
      await removeKey()
      if (providerRef.current !== targetProvider) return

      setApiKey('')
      setShowKey(false)
      setEditing(false)
      setConfirmingRemove(false)
      resetVerification()
      onRemoved()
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
    setTestedConfigKey(testConfigKey ?? null)
    setVerification('testing')

    try {
      await testKey()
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

  const applyExternalKeyChange = (nextHasKey: boolean) => {
    setError(null)
    resetVerification()
    if (nextHasKey) return

    setEditing(false)
    setApiKey('')
    setShowKey(false)
    setConfirmingRemove(false)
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

  return {
    apiKey,
    editing,
    showKey,
    pending,
    error,
    verification: effectiveVerification,
    confirmingRemove,
    focusRequest,
    handleApiKeyChange,
    toggleShowKey,
    handleSave,
    handleRemove,
    handleTest,
    startEditing,
    cancelEditing,
    startRemove,
    cancelRemove,
    applyExternalKeyChange,
    handleKeyDown,
  }
}

export function useProviderKeySection(
  adapter: ProviderKeyAdapter,
): ProviderKeySectionModel {
  const status = useProviderKeyStatus({
    enabled: adapter.enabled,
    provider: adapter.provider,
    readStatus: adapter.readStatus,
  })
  const editor = useProviderKeyEditor({
    provider: adapter.provider,
    hasKey: status.hasKey,
    saveKey: adapter.saveKey,
    removeKey: adapter.removeKey,
    testKey: adapter.testKey,
    testConfigKey: adapter.testConfigKey,
    onSaved: status.markSaved,
    onRemoved: status.markRemoved,
  })

  useProviderKeyEvents({
    enabled: adapter.enabled,
    provider: adapter.provider,
    onKeyChanged: (info) => {
      status.applyExternalKeyChange(info)
      editor.applyExternalKeyChange(info.hasKey)
    },
  })

  return {
    desktop: status.desktop,
    status: status.status,
    statusError: status.statusError,
    hasKey: status.hasKey,
    lastFour: status.lastFour,
    apiKey: editor.apiKey,
    editing: editor.editing,
    showKey: editor.showKey,
    pending: editor.pending,
    error: editor.error,
    verification: editor.verification,
    confirmingRemove: editor.confirmingRemove,
    focusRequest: editor.focusRequest,
    handleApiKeyChange: editor.handleApiKeyChange,
    toggleShowKey: editor.toggleShowKey,
    handleSave: editor.handleSave,
    handleRemove: editor.handleRemove,
    handleTest: editor.handleTest,
    startEditing: editor.startEditing,
    cancelEditing: editor.cancelEditing,
    startRemove: editor.startRemove,
    cancelRemove: editor.cancelRemove,
    handleKeyDown: editor.handleKeyDown,
    providerLabel: adapter.providerLabel,
    providerOption: adapter.providerOption,
    hint: adapter.hint,
    envHint: adapter.envHint,
    docUrl: adapter.docUrl,
    testLabel: adapter.testLabel,
    testPendingLabel: adapter.testPendingLabel,
    testSuccessMessage: adapter.testSuccessMessage,
    removeWarning: adapter.removeWarning,
  }
}
