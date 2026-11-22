// LLM cleanup catalogs and validation shared by the model/ sections.
// Kept data-only: no components, no hooks.

import {
  FALLBACK_LLM_PROVIDER_IDS,
  LLM_MAX_TOKENS_MAX,
  LLM_MAX_TOKENS_MIN,
  LLM_PROMPT_MAX_CHARS,
  LLM_TEMPERATURE_MAX,
  LLM_TEMPERATURE_MIN,
  type LlmProviderId,
} from '@/lib/tauri'

type ProviderMeta = {
  label: string
  hint: string
  keyPlaceholder?: string
  keyPrefix?: string
}

const PROVIDER_META: Record<LlmProviderId, ProviderMeta> = {
  local: {
    label: 'Self-hosted',
    hint: 'OpenAI-compatible endpoint such as Ollama or LM Studio',
  },
  openai: {
    label: 'OpenAI',
    hint: 'Cloud, requires an OpenAI API key',
    keyPlaceholder: 'sk-...',
    keyPrefix: 'sk-',
  },
  azure: {
    label: 'Azure OpenAI',
    hint: 'Cloud, requires a resource endpoint and API key',
    keyPlaceholder: 'Azure API key',
  },
  anthropic: {
    label: 'Anthropic',
    hint: 'Cloud, requires an Anthropic API key',
    keyPlaceholder: 'sk-ant-...',
    keyPrefix: 'sk-ant-',
  },
  'gcp.gemini': {
    label: 'Google Gemini',
    hint: 'Cloud, requires a Google AI API key',
    keyPlaceholder: 'AIza...',
    keyPrefix: 'AIza',
  },
  xai: {
    label: 'xAI',
    hint: 'Cloud, requires an xAI API key',
    keyPlaceholder: 'xai-...',
    keyPrefix: 'xai-',
  },
  deepseek: {
    label: 'DeepSeek',
    hint: 'Cloud, requires a DeepSeek API key',
    keyPlaceholder: 'sk-...',
    keyPrefix: 'sk-',
  },
  mistral: {
    label: 'Mistral',
    hint: 'Cloud, requires a Mistral API key',
  },
  groq: {
    label: 'Groq',
    hint: 'Cloud, requires a Groq API key',
    keyPlaceholder: 'gsk_...',
    keyPrefix: 'gsk_',
  },
  cohere: {
    label: 'Cohere',
    hint: 'Cloud, requires a Cohere API key',
  },
  perplexity: {
    label: 'Perplexity',
    hint: 'Cloud, requires a Perplexity API key',
    keyPlaceholder: 'pplx-...',
    keyPrefix: 'pplx-',
  },
  together: {
    label: 'Together AI',
    hint: 'Cloud, requires a Together API key',
  },
  openrouter: {
    label: 'OpenRouter',
    hint: 'Cloud, requires an OpenRouter API key',
    keyPlaceholder: 'sk-or-...',
    keyPrefix: 'sk-or-',
  },
  huggingface: {
    label: 'Hugging Face',
    hint: 'Cloud, requires a Hugging Face token',
    keyPlaceholder: 'hf_...',
    keyPrefix: 'hf_',
  },
  hyperbolic: { label: 'Hyperbolic', hint: 'Cloud, requires a Hyperbolic API key' },
  mira: { label: 'Mira', hint: 'Cloud, requires a Mira API key' },
  venice: { label: 'Venice AI', hint: 'Cloud, requires a Venice API key' },
  doubleword: { label: 'Doubleword', hint: 'Cloud, requires a Doubleword API key' },
  zai: {
    label: 'Z.ai',
    hint: 'Cloud, requires a Z.ai API key',
  },
  minimax: {
    label: 'MiniMax',
    hint: 'Cloud, requires a MiniMax API key',
  },
  moonshot: {
    label: 'Moonshot AI',
    hint: 'Cloud, requires a Moonshot API key',
    keyPlaceholder: 'sk-...',
    keyPrefix: 'sk-',
  },
  xiaomimimo: { label: 'Xiaomi MiMo', hint: 'Cloud, requires a Xiaomi MiMo API key' },
}

export const LLM_PROVIDER_OPTIONS = FALLBACK_LLM_PROVIDER_IDS.map((value) => ({
  value,
  ...PROVIDER_META[value],
}))

export function isLocalProvider(provider: string): boolean {
  return provider === 'local'
}

export function isAzureProvider(provider: string): boolean {
  return provider === 'azure'
}

const catalogProviderNames = new Map<string, string>()

/** Registers catalog names so `providerLabel` can resolve ids outside the
 *  browser-dev fallback list. Called by `useLlmProviders`. */
export function registerProviderNames(providers: { id: string; name: string }[]): void {
  for (const provider of providers) catalogProviderNames.set(provider.id, provider.name)
}

export function providerLabel(provider: string): string {
  return (
    catalogProviderNames.get(provider) ??
    LLM_PROVIDER_OPTIONS.find((option) => option.value === provider)?.label ??
    provider
  )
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

export function validateAzureBaseUrl(value: string): string | null {
  const raw = value.trim()
  if (!raw) return 'Add the Azure resource endpoint.'
  let url: URL
  try {
    url = new URL(raw)
  } catch {
    return 'Enter a valid Azure resource endpoint.'
  }
  if (url.protocol !== 'https:') return 'Use an https:// Azure resource endpoint.'
  if (url.username || url.password) return 'Remove credentials from the endpoint.'
  if (url.search) return 'Remove the query string from the endpoint.'
  if (url.hash) return 'Remove the fragment from the endpoint.'
  if (url.pathname.replace(/\/+$/, '')) {
    return 'Use the resource endpoint without a path.'
  }
  return null
}

export function validateProviderBaseUrl(provider: string, value: string): string | null {
  if (isLocalProvider(provider)) return validateLocalBaseUrl(value)
  if (isAzureProvider(provider)) return validateAzureBaseUrl(value)
  return null
}
