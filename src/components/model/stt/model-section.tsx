"use client"

import { Cpu, ChevronDown, Download } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { ScrollArea } from '@/components/ui/scroll-area'
import {
  NO_DOWNLOAD_PROGRESS,
  NO_WHISPER_MODELS,
  PROVIDER_MODEL_OPTIONS,
  WHISPER_MODEL_OPTIONS,
  type WhisperModelOption,
  type WhisperProviderOption,
} from './options'

/** Shown beside a model that cannot run here, with the reason. Selection stays
 *  allowed — the user may free memory first, or switch to CPU themselves. */
function CapabilityNote({ opt }: { opt: WhisperModelOption }) {
  if (opt.capability === 'ok' || opt.capability === 'notDownloaded') return null
  const insufficient = opt.capability === 'insufficientMemory'
  return (
    <span className="flex items-start gap-1 text-xs text-muted-foreground">
      <span aria-hidden>⚠</span>
      <span>{opt.capability_hint ?? (insufficient ? 'Not enough free memory.' : 'Low on free memory.')}</span>
    </span>
  )
}

function ModelRadioRow({
  opt,
  downloaded,
  isLocal,
}: {
  opt: WhisperModelOption
  downloaded: boolean
  isLocal: boolean
}) {
  return (
    <DropdownMenuRadioItem value={opt.value} className="gap-2">
      <div className="flex flex-col items-start">
        <span className="flex items-center gap-1.5 font-medium">
          {opt.label}
          {isLocal && opt.params && opt.size && (
            <span className="text-xs font-normal text-muted-foreground">
              ({opt.params}, {opt.size})
            </span>
          )}
          {downloaded ? (
            <Badge variant="secondary" className="ml-1 px-1 py-0 text-[10px]">
              ✓
            </Badge>
          ) : (
            <Badge variant="outline" className="ml-1 px-1 py-0 text-[10px]">
              ↓
            </Badge>
          )}
        </span>
        <span className="text-xs text-muted-foreground">{opt.hint ?? ''}</span>
{isLocal && <CapabilityNote opt={opt} />}
      </div>
      </DropdownMenuRadioItem>
    )
  }

function DownloadStatus({
  whisperModel,
  currentLabel,
  currentSize,
  isDownloading,
  progress,
  onDownloadModel,
}: {
  whisperModel: string
  currentLabel: string
  currentSize?: string
  isDownloading?: string | null
  progress?: { downloaded: number; total: number }
  onDownloadModel?: (file: string) => void
}) {
  const pct =
    progress && progress.total > 0 ? Math.round((progress.downloaded / progress.total) * 100) : null
  return (
    <>
      <div className="flex items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={isDownloading === whisperModel}
          onClick={() => onDownloadModel?.(whisperModel)}
          className="gap-1.5"
        >
          <Download className="size-3.5" />
          {isDownloading === whisperModel ? 'Downloading…' : `Download ${currentLabel}`}
        </Button>
        <span className="text-xs text-muted-foreground">
          Not downloaded yet{currentSize ? ` (${currentSize})` : ''}.
        </span>
      </div>
      {pct !== null && isDownloading === whisperModel && (
        <div className="flex items-center gap-2">
          <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted">
            <div className="h-full bg-primary transition-[width]" style={{ width: `${pct}%` }} />
          </div>
          <span className="text-xs tabular-nums text-muted-foreground">{pct}%</span>
        </div>
      )}
    </>
  )
}

export function ModelSection({
  whisperProvider,
  whisperModel,
  onWhisperModelChange,
  whisperModels = NO_WHISPER_MODELS,
  onDownloadModel,
  downloadProgress = NO_DOWNLOAD_PROGRESS,
  isDownloading = null,
}: {
  whisperProvider: string
  whisperModel: string
  onWhisperModelChange?: (m: string) => void
  whisperModels?: WhisperModelOption[]
  onDownloadModel?: (file: string) => void
  downloadProgress?: Record<string, { downloaded: number; total: number }>
  isDownloading?: string | null
}) {
  const isLocal = whisperProvider === 'local'
  const providerModels = isLocal
    ? WHISPER_MODEL_OPTIONS
    : (PROVIDER_MODEL_OPTIONS[whisperProvider as WhisperProviderOption] as unknown as typeof WHISPER_MODEL_OPTIONS) ?? []
  const current =
    (providerModels as unknown as { value: string; label: string; params?: string; size?: string; hint?: string }[]).find(
      (o) => o.value === whisperModel,
    ) ??
    WHISPER_MODEL_OPTIONS.find((o) => o.value === whisperModel) ??
    WHISPER_MODEL_OPTIONS.find((o) => o.value === 'ggml-base.bin')!
  const modelInfo = whisperModels.find((m) => m.value === whisperModel) as WhisperModelOption | undefined
  const isDownloaded = isLocal ? (modelInfo?.is_downloaded ?? false) : true

  return (
    <div className="grid gap-2">
      <Label htmlFor="whisperModel" className="flex items-center gap-2">
        <Cpu className="size-4 text-muted-foreground" />
        Model
        <Badge variant="outline" className="text-xs">
          {isLocal ? (isDownloaded ? '✓ Downloaded' : '↓ Download needed') : 'No download needed'}
        </Badge>
      </Label>
      <DropdownMenu>
        <DropdownMenuTrigger
          id="whisperModel"
          render={
            <Button variant="outline" className="w-full justify-between font-normal">
              <span className="flex items-center gap-2">
                <span className="font-medium">{(current as unknown as { label: string }).label}</span>
                {isLocal && (current as unknown as { params?: string }).params && (
                  <span className="text-xs text-muted-foreground">
                    {(current as unknown as { params: string; size: string }).params},{' '}
                    {(current as unknown as { params: string; size: string }).size}
                  </span>
                )}
              </span>
              <ChevronDown className="size-4 shrink-0 opacity-50" />
            </Button>
          }
        />
        <DropdownMenuContent align="start" className="w-[--anchor-width] overflow-y-hidden p-0">
          <div className="p-1 pb-0">
            <DropdownMenuGroup>
              <DropdownMenuLabel>{isLocal ? 'STT model (download to use)' : `Model for ${whisperProvider}`}</DropdownMenuLabel>
            </DropdownMenuGroup>
            <DropdownMenuSeparator />
          </div>
          <ScrollArea className={isLocal ? 'h-80' : 'max-h-80'}>
            <div className="p-1">
              <DropdownMenuRadioGroup
                value={whisperModel}
                onValueChange={(v) => {
                  if (v) onWhisperModelChange?.(v)
                }}
              >
                {(isLocal
                  ? WHISPER_MODEL_OPTIONS
                  : (PROVIDER_MODEL_OPTIONS[whisperProvider as WhisperProviderOption] as unknown as typeof WHISPER_MODEL_OPTIONS)
                ).map((opt) => {
const info = isLocal ? whisperModels.find((m) => m.value === opt.value) : null
                    const downloaded = isLocal ? (info?.is_downloaded ?? false) : true
                    // `info` carries the capability fields the static catalog lacks.
                    return (
                      <ModelRadioRow
                        key={opt.value}
                        opt={{ ...opt, ...info }}
                        downloaded={downloaded}
                        isLocal={isLocal}
                      />
                    )
                })}
              </DropdownMenuRadioGroup>
            </div>
          </ScrollArea>
        </DropdownMenuContent>
      </DropdownMenu>

      {!isDownloaded && (
        <DownloadStatus
          whisperModel={whisperModel}
          currentLabel={(current as unknown as { label: string }).label}
          currentSize={(current as unknown as { size?: string }).size}
          isDownloading={isDownloading}
          progress={downloadProgress[whisperModel]}
          onDownloadModel={onDownloadModel}
        />
      )}
      <p className="text-xs text-muted-foreground">
        Pick any model that fits your machine. The next dictation uses it. Large models need a
        1.5 to 3GB download.
      </p>
    </div>
  )
}

