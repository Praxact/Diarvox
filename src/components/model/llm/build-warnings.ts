import type { LlmProviderOption } from '@/lib/tauri'
import type { ProviderKeyStatus } from '../shared/provider-key/types'
import {
  providerLabel,
  validateLlmMaxTokens,
  validateLlmPrompt,
  validateLlmTemperature,
  validateModelId,
  validateProviderBaseUrl,
} from './options'

export function buildLlmWarnings({
  enabled,
  provider,
  model,
  baseUrl,
  prompt,
  maxTokens,
  temperature,
  endpoint,
  local,
  keyStatus,
  keyError,
}: {
  enabled: boolean
  provider: LlmProviderOption
  model: string
  baseUrl: string
  prompt: string
  maxTokens: number
  temperature: number
  endpoint: boolean
  local: boolean
  keyStatus: ProviderKeyStatus
  keyError: string | null
}): string[] {
  if (!enabled) return []

  const warnings: string[] = []
  const modelError = validateModelId(model)
  if (modelError) warnings.push(modelError)
  const promptError = validateLlmPrompt(prompt)
  if (promptError) warnings.push(promptError)
  const maxTokensError = validateLlmMaxTokens(maxTokens)
  if (maxTokensError) warnings.push(maxTokensError)
  const temperatureError = validateLlmTemperature(temperature)
  if (temperatureError) warnings.push(temperatureError)
  if (endpoint) {
    const urlError = validateProviderBaseUrl(provider, baseUrl)
    if (urlError) warnings.push(urlError)
  }
  if (!local && keyStatus === 'missing' && !keyError) {
    warnings.push(`Add an API key for ${providerLabel(provider)}.`)
  }
  return warnings
}
