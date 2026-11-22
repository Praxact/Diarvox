import type { KeyboardEvent } from 'react'

export type ProviderKeyStatus = 'checking' | 'saved' | 'missing' | 'unavailable'
export type ProviderKeyVerification = 'untested' | 'testing' | 'verified' | 'failed'
export type ProviderKeyPendingAction = 'save' | 'remove' | 'test' | null
export type ProviderKeyFocusTarget =
  | 'input'
  | 'replace'
  | 'remove'
  | 'confirm-remove'
  | 'test'

export interface ProviderKeyInfo {
  hasKey: boolean
  lastFour: string | null
}

export interface ProviderKeyOption {
  keyPlaceholder?: string
  keyPrefix?: string
}

export interface ProviderKeyCopy {
  providerLabel: string
  providerOption?: ProviderKeyOption
  hint: string
  envHint?: string | null
  docUrl?: string | null
  testLabel: string
  testPendingLabel: string
  testSuccessMessage: string
  removeWarning: string
}

export interface ProviderKeyAdapter extends ProviderKeyCopy {
  enabled: boolean
  provider: string
  readStatus: () => Promise<ProviderKeyInfo>
  saveKey: (key: string) => Promise<void>
  removeKey: () => Promise<void>
  testKey: () => Promise<void>
  /** LLM-only: changes when settings that affect the cleanup test change. */
  testConfigKey?: string
}

export interface ProviderKeySectionState {
  desktop: boolean
  status: ProviderKeyStatus
  statusError: string | null
  hasKey: boolean
  lastFour: string | null
  apiKey: string
  editing: boolean
  showKey: boolean
  pending: ProviderKeyPendingAction
  error: string | null
  verification: ProviderKeyVerification
  confirmingRemove: boolean
  focusRequest: {
    target: ProviderKeyFocusTarget
    id: number
  } | null
  handleApiKeyChange: (value: string) => void
  toggleShowKey: () => void
  handleSave: () => Promise<void>
  handleRemove: () => Promise<void>
  handleTest: () => Promise<void>
  startEditing: () => void
  cancelEditing: () => void
  startRemove: () => void
  cancelRemove: () => void
  handleKeyDown: (event: KeyboardEvent<HTMLDivElement>) => void
}

export type ProviderKeySectionModel = ProviderKeySectionState & ProviderKeyCopy
