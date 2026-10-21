// LLM cleanup catalogs and validation shared by the model/ sections.
// Kept data-only: no components, no hooks, no side effects.

import {
  LLM_MAX_TOKENS_MAX,
  LLM_MAX_TOKENS_MIN,
  LLM_PROMPT_MAX_CHARS,
  LLM_TEMPERATURE_MAX,
  LLM_TEMPERATURE_MIN,
  type LlmProviderOption,
} from '@/lib/tauri'

export type LlmKeyStatus = 'checking' | 'saved' | 'missing' | 'unavailable'

export const DEFAULT_LLM_BASE_URL = 'http://localhost:11434/v1'

export const LLM_PROVIDER_OPTIONS: {
  value: LlmProviderOption
  label: string
  hint: string
}[] = [
  {
    value: 'local',
    label: 'Self-hosted',
    hint: 'OpenAI-compatible endpoint such as Ollama, LM Studio, or OpenCode',
  },
  { value: 'openai', label: 'OpenAI', hint: 'Cloud, requires an OpenAI API key' },
  { value: 'openrouter', label: 'OpenRouter', hint: 'Cloud, requires an OpenRouter API key' },
]

export function isLocalProvider(provider: string): boolean {
  return provider === 'local'
}

export function providerLabel(provider: string): string {
  return LLM_PROVIDER_OPTIONS.find((option) => option.value === provider)?.label ?? provider
}

export function validateModelId(value: string): string | null {
  const model = value.trim()
  if (!model) return 'Add a model ID.'
  if (model.length > 200) return 'Model ID is too long.'
  if (/\s/.test(model)) return 'Model IDs cannot contain spaces.'
  return null
}

export function validateLlmPrompt(value: string): string | null {
  if (!value.trim()) return 'Add cleanup instructions.'
  if (value.length > LLM_PROMPT_MAX_CHARS)
    return `Cleanup instructions must be at most ${LLM_PROMPT_MAX_CHARS} characters.`
  return null
}

export function validateLlmMaxTokens(value: number): string | null {
  if (!Number.isInteger(value)) return 'Max tokens must be a whole number.'
  if (value < LLM_MAX_TOKENS_MIN || value > LLM_MAX_TOKENS_MAX)
    return `Max tokens must be between ${LLM_MAX_TOKENS_MIN} and ${LLM_MAX_TOKENS_MAX}.`
  return null
}

export function validateLlmTemperature(value: number): string | null {
  if (!Number.isFinite(value)) return 'Temperature must be a number.'
  if (value < LLM_TEMPERATURE_MIN || value > LLM_TEMPERATURE_MAX)
    return `Temperature must be between ${LLM_TEMPERATURE_MIN} and ${LLM_TEMPERATURE_MAX}.`
  return null
}

export function validateLocalBaseUrl(value: string): string | null {
  const raw = value.trim()
  if (!raw) return 'Add the local endpoint URL.'
  let url: URL
  try {
    url = new URL(raw)
  } catch {
    return 'Enter a valid URL.'
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') {
    return 'Use http:// or https://.'
  }
  if (url.username || url.password) return 'Remove credentials from the URL.'
  if (url.search) return 'Remove the query string from the URL.'
  if (url.hash) return 'Remove the fragment from the URL.'
  const host = url.hostname.replace(/^\[|\]$/g, '')
  const loopback =
    host === 'localhost' || host === '127.0.0.1' || host === '::1' || /^127\./.test(host)
  if (url.protocol === 'http:' && !loopback) {
    return 'Use https:// for a remote endpoint.'
  }
  return null
}
