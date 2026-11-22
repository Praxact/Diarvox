import {
  getLlmKeyStatus,
  isTauri,
  setLlmKey,
  testLlmCleanup,
  type LlmProviderOption,
} from '@/lib/tauri'
import { useProviderKeySection } from '../shared/provider-key/use-provider-key-section'
import type { ProviderKeySectionModel } from '../shared/provider-key/types'
import { isSharedKeyProvider } from '../shared/provider-keys'
import { isLocalProvider, LLM_PROVIDER_OPTIONS } from './options'
import { useLlmProviders } from './use-llm-providers'

export function useLlmKeySection({
  provider,
  model,
  baseUrl,
  prompt,
  maxTokens,
  temperature,
}: {
  provider: LlmProviderOption
  model: string
  baseUrl: string
  prompt: string
  maxTokens: number
  temperature: number
}): ProviderKeySectionModel {
  const desktop = isTauri()
  const { labelFor, optionFor } = useLlmProviders()
  const providerOption = LLM_PROVIDER_OPTIONS.find(
    (option) => option.value === provider,
  )
  const providerInfo = optionFor(provider)
  const providerLabel = labelFor(provider)
  const shared = providerInfo?.sharesKeyWithStt ?? isSharedKeyProvider(provider)
  const hint = !desktop
    ? 'Key storage is available in the desktop app. The browser preview cannot read or save API keys.'
    : shared
      ? 'Shared with transcription when the same provider is selected. Stored in Windows Credential Manager; deleting it affects both. Never in settings.json or logs.'
      : 'Stored in Windows Credential Manager. Never in settings.json or logs.'
  const testConfigKey = JSON.stringify([
    provider,
    model,
    baseUrl,
    prompt,
    maxTokens,
    temperature,
  ])

  return useProviderKeySection({
    enabled: !isLocalProvider(provider),
    provider,
    providerLabel,
    providerOption,
    hint,
    envHint: providerInfo?.envHint ?? null,
    docUrl: providerInfo?.docUrl ?? null,
    testLabel: 'Test cleanup',
    testPendingLabel: 'Testing cleanup with the saved key…',
    testSuccessMessage: 'Cleanup test passed with the current settings.',
    removeWarning: shared
      ? 'Remove the saved key? Cleanup and transcription will stop working until you add it again.'
      : 'Remove the saved key? Cleanup will stop working until you add it again.',
    readStatus: () => getLlmKeyStatus(provider),
    saveKey: (key) => setLlmKey(provider, key),
    removeKey: () => setLlmKey(provider, ''),
    testKey: async () => {
      await testLlmCleanup({
        provider,
        model,
        baseUrl,
        prompt,
        maxTokens,
        temperature,
      })
    },
    testConfigKey,
  })
}
