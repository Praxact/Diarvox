'use client'

import { invoke } from '@tauri-apps/api/core'
import { isTauri } from '@/lib/tauri'
import { ProviderKeySection } from '../shared/provider-key/provider-key-section'
import { useProviderKeySection } from '../shared/provider-key/use-provider-key-section'
import type { ProviderKeyInfo } from '../shared/provider-key/types'
import { isSharedKeyProvider } from '../shared/provider-keys'
import { WHISPER_PROVIDER_OPTIONS } from './options'

export function ApiKeySection({ whisperProvider }: { whisperProvider: string }) {
  const desktop = isTauri()
  const providerOption = WHISPER_PROVIDER_OPTIONS.find(
    (option) => option.value === whisperProvider,
  )
  const providerLabel = providerOption?.label ?? whisperProvider
  const shared = isSharedKeyProvider(whisperProvider)
  const hint = !desktop
    ? 'Key storage is available in the desktop app. The browser preview cannot read or save API keys.'
    : shared
      ? 'Shared with LLM cleanup when the same provider is selected. Stored in Windows Credential Manager; deleting it affects both. Never in settings.json or logs.'
      : 'Stored in Windows Credential Manager. Never in settings.json or logs.'
  const section = useProviderKeySection({
    enabled: true,
    provider: whisperProvider,
    providerLabel,
    providerOption,
    hint,
    testLabel: 'Test key',
    testPendingLabel: 'Testing key with a silent sample…',
    testSuccessMessage: 'Key verified with a silent audio sample.',
    removeWarning: shared
      ? 'Remove the saved key? Transcription and cleanup will stop working until you add it again.'
      : 'Remove the saved key? Transcription will stop working until you add it again.',
    readStatus: () =>
      invoke<ProviderKeyInfo>('get_api_key_status', {
        provider: whisperProvider,
      }),
    saveKey: async (key) => {
      await invoke('set_api_key', { provider: whisperProvider, key })
    },
    removeKey: async () => {
      await invoke('set_api_key', { provider: whisperProvider, key: '' })
    },
    testKey: async () => {
      await invoke('test_whisper_key', { provider: whisperProvider })
    },
  })

  return <ProviderKeySection section={section} />
}
