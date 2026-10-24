/**
 * Providers whose API key is shared between cloud STT and LLM cleanup.
 * Keep in sync with the cloud entries in `WHISPER_PROVIDER_OPTIONS`.
 */
export const SHARED_KEY_PROVIDERS = ['groq', 'openai', 'openrouter'] as const

const sharedKeyProviders = new Set<string>(SHARED_KEY_PROVIDERS)

export function isSharedKeyProvider(provider: string): boolean {
  return sharedKeyProviders.has(provider)
}
