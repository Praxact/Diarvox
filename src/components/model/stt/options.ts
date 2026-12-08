// Shared STT option catalogs + types (imported by the model/ sections).
// Kept data-only: no components, no hooks, no side effects.

import type { CloudSttModel, WhisperProviderOption } from '@/lib/tauri'

// Canonically declared in lib/tauri.ts, next to the settings payload that
// uses it. Re-exported here because the model/ sections import from here.
export type { WhisperProviderOption }

/** Whether a model can run on this machine given current free memory. Mirrors
 *  the Rust `ModelCapability` enum. */
export type ModelCapability = 'ok' | 'tight' | 'insufficientMemory' | 'notDownloaded'

export interface WhisperModelOption {
  value: string
  label: string
  params?: string
  size?: string
  hint?: string
  is_downloaded?: boolean
  /** True when an installed resource copy exists (read-only in packages). */
  is_bundled?: boolean
  /** True when a writable downloaded copy exists and may be deleted. */
  can_delete?: boolean
  /** Peak memory the model needs, in MB. Null when not downloaded. */
  required_memory_mb?: number | null
  /** True when `required_memory_mb` came from the model's own ggml header. */
  requirements_are_measured?: boolean
  /** Whether the model can run here now. */
  capability?: ModelCapability
  /** Plain-language reason when `capability` is not `ok`. */
  capability_hint?: string | null
  /** Free physical memory, in MB. */
  available_memory_mb?: number
}

/** Shared model selection/download/delete state and handlers. */
export interface WhisperModelControlProps {
  whisperModel: string
  onWhisperModelChange?: (m: string) => void
  whisperModels?: WhisperModelOption[]
  onDownloadModel?: (file: string) => void
  onDeleteModel?: (file: string) => Promise<void>
  downloadProgress?: Record<string, { downloaded: number; total: number }>
  isDownloading?: string | null
}

export const WHISPER_MODEL_OPTIONS: { value: string; label: string; params: string; size: string; hint: string }[] = [
  { value: 'ggml-tiny.bin', label: 'tiny', params: '39M', size: '75MB', hint: 'fastest, lowest accuracy' },
  { value: 'ggml-tiny.en.bin', label: 'tiny.en', params: '39M', size: '75MB', hint: 'tiny English-only' },
  { value: 'ggml-base.bin', label: 'base', params: '74M', size: '147MB', hint: 'balanced multilingual' },
  { value: 'ggml-base.en.bin', label: 'base.en', params: '74M', size: '142MB', hint: 'balanced English-only' },
  { value: 'ggml-small.bin', label: 'small', params: '244M', size: '488MB', hint: 'better accuracy, ~3× base' },
  { value: 'ggml-small.en.bin', label: 'small.en', params: '244M', size: '466MB', hint: 'small English-only' },
  { value: 'ggml-medium.bin', label: 'medium', params: '769M', size: '1.5GB', hint: 'high accuracy, ~3× small' },
  { value: 'ggml-medium.en.bin', label: 'medium.en', params: '769M', size: '1.5GB', hint: 'medium English-only' },
  { value: 'ggml-large-v3.bin', label: 'large-v3', params: '1550M', size: '2.9GB', hint: 'best multilingual, slow' },
  { value: 'ggml-large-v3-turbo.bin', label: 'large-v3-turbo', params: '809M', size: '1.6GB', hint: 'large accuracy at medium speed' },
]

export const WHISPER_PROVIDER_OPTIONS: {
  value: WhisperProviderOption
  label: string
  hint: string
  keyPlaceholder?: string
  keyPrefix?: string
}[] = [
  { value: 'local', label: 'Local', hint: 'offline, no data leaves device' },
  {
    value: 'groq',
    label: 'Groq',
    hint: 'cloud, fast',
    keyPlaceholder: 'gsk_...',
    keyPrefix: 'gsk_',
  },
  {
    value: 'openai',
    label: 'OpenAI',
    hint: 'cloud, standard',
    keyPlaceholder: 'sk-...',
    keyPrefix: 'sk-',
  },
  {
    value: 'openrouter',
    label: 'OpenRouter',
    hint: 'cloud, proxy',
    keyPlaceholder: 'sk-or-...',
    keyPrefix: 'sk-or-',
  },
]

export const COMPUTE_OPTIONS: { value: 'auto' | 'cpu' | 'gpu'; label: string; hint: string }[] = [
  { value: 'auto', label: 'Auto (recommended)', hint: 'self-test picks GPU or CPU' },
  { value: 'cpu', label: 'CPU only', hint: 'slower, always correct' },
  { value: 'gpu', label: 'GPU only', hint: 'fastest, ignores the self-test' },
]

/** Stable empty defaults (module scope — inline `[]`/`{}` literals would break memoization). */
export const NO_WHISPER_MODELS: WhisperModelOption[] = []
export const NO_DOWNLOAD_PROGRESS: Record<string, { downloaded: number; total: number }> = {}

export const PROVIDER_MODEL_OPTIONS: Record<WhisperProviderOption, { value: string; label: string }[]> = {  local: WHISPER_MODEL_OPTIONS.map((o) => ({ value: o.value, label: `${o.label} (${o.params}, ${o.size})` })),
  groq: [
    { value: 'whisper-large-v3', label: 'whisper-large-v3' },
    { value: 'whisper-large-v3-turbo', label: 'whisper-large-v3-turbo' },
  ],
  openai: [
    { value: 'gpt-transcribe', label: 'gpt-transcribe' },
    { value: 'whisper-1', label: 'whisper-1' },
  ],
  openrouter: [
    { value: 'openai/whisper-large-v3', label: 'openai/whisper-large-v3' },
    { value: 'openai/whisper-1', label: 'openai/whisper-1' },
  ],
}

/** Local models when available, otherwise the provider's cloud catalog. */
export function getWhisperModelOptions(
  provider: string,
  localModels: WhisperModelOption[],
): WhisperModelOption[] {
  if (provider !== 'local') {
    return PROVIDER_MODEL_OPTIONS[provider as WhisperProviderOption] ?? []
  }
  return localModels.length > 0 ? localModels : WHISPER_MODEL_OPTIONS
}

/** Selected model, falling back to the provider row or a label-only entry. */
export function getCurrentWhisperModel(
  models: WhisperModelOption[],
  modelInfo: WhisperModelOption | undefined,
  value: string,
): WhisperModelOption {
  return (
    models.find((model) => model.value === value) ??
    modelInfo ?? { value, label: value }
  )
}

const retireFormat = new Intl.DateTimeFormat('en', { month: 'short', year: 'numeric' })

/** `whisper-1` + `2027-02-26` → `whisper-1 (retires Feb 2027)`. */
function withRetireDate(label: string, iso: string | null | undefined): string {
  if (!iso) return label
  const date = new Date(`${iso}T00:00:00Z`)
  if (Number.isNaN(date.getTime())) return label
  return `${label} (retires ${retireFormat.format(date)})`
}

/** Curated entries keep their order and labels; models the provider added are
 *  appended. Curated entries the provider no longer lists stay selectable, so
 *  a saved setting never breaks. Retirement dates come from the provider. */
export function mergeCloudModelOptions(
  provider: string,
  discovered: CloudSttModel[] | null,
): { value: string; label: string }[] {
  const curated = PROVIDER_MODEL_OPTIONS[provider as WhisperProviderOption] ?? []
  if (!discovered?.length) return curated

  const retireDates = new Map(discovered.map((model) => [model.id, model.shutdown_date]))
  const known = new Set(curated.map((option) => option.value))
  return [
    ...curated.map((option) => ({
      value: option.value,
      label: withRetireDate(option.label, retireDates.get(option.value)),
    })),
    ...discovered
      .filter((model) => !known.has(model.id))
      .map((model) => ({
        value: model.id,
        label: withRetireDate(model.id, model.shutdown_date),
      })),
  ]
}

/** Whether the selected local model needs a download or memory warning. */
export function whisperModelNeedsAttention(
  isLocal: boolean,
  isDownloaded: boolean,
  modelInfo: WhisperModelOption | undefined,
): boolean {
  if (!isLocal) return false
  if (!isDownloaded) return true
  return (
    modelInfo?.capability === 'tight' ||
    modelInfo?.capability === 'insufficientMemory'
  )
}

/** Helper copy under the model label. */
export function whisperModelHelpText(isLocal: boolean): string {
  return isLocal
    ? 'Pick any model that fits your machine. The next dictation uses it. Large models need a 1.5–3 GB download.'
    : 'The next dictation uses this cloud model. It runs on the provider, not on this machine.'
}

const titleCase = (s: string) =>
  s
    .split('-')
    .map((part) => (part ? part[0].toUpperCase() + part.slice(1) : part))
    .join(' ')

/** User-friendly display name for a model id: `ggml-base.bin` → `Whisper
 * Base`, `ggml-base.en.bin` → `Whisper Base (English)`. Cloud ids are
 * prettified the same way (`openai/whisper-large-v3` → `Whisper Large V3`).
 * Unknown ids pass through unchanged — never blank the UI. */
export function formatModelName(file: string): string {
  const base = file.split('/').pop() ?? file
  const catalogued = WHISPER_MODEL_OPTIONS.find((o) => o.value === base)?.label
  const raw = (catalogued ?? base.replace(/\.bin$/, '')).split('/').pop() ?? base
  const english = raw.endsWith('.en')
  const core = english ? raw.slice(0, -3) : raw
  const short = core.replace(/^whisper-/, '')
  if (!short) return file
  const pretty = titleCase(short)
  const withLang = english ? `${pretty} (English)` : pretty
  return raw === short && !english && !catalogued ? withLang : `Whisper ${withLang}`
}

/** Shared status text for a model row, the selected-model card, and the
 *  dashboard. Keep the ordering so "downloading" wins over stale capability. */
export function modelStatusLabel(
  downloaded: boolean,
  downloading: boolean,
  capability?: ModelCapability,
  bundled = false,
  canDelete = false,
): string {
  if (downloading) return 'Downloading…'
  if (!downloaded) return 'Download needed'
  if (bundled && !canDelete) return 'Included'
  if (capability === 'insufficientMemory') return 'May not fit'
  if (capability === 'tight') return 'Low memory'
  return 'Downloaded'
}
