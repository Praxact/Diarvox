"use client"

import { useState } from 'react'
import { ChevronDown, CircleAlert, Cpu, Download, RotateCw, Trash2 } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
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
import { InfoTip } from '@/components/shared/info-tip'
import { LocalModelTest } from './local-model-test'
import {
  NO_DOWNLOAD_PROGRESS,
  NO_WHISPER_MODELS,
  getCurrentWhisperModel,
  getWhisperModelOptions,
  mergeCloudModelOptions,
  modelStatusLabel,
  whisperModelHelpText,
  whisperModelNeedsAttention,
  type WhisperModelControlProps,
  type WhisperModelOption,
} from './options'
import { useCloudSttModels } from './use-cloud-models'

/** Shown beside a model that cannot run here, with the reason. Selection stays
 *  allowed — the user may free memory first, or switch to CPU themselves. */
function CapabilityNote({ opt }: { opt: WhisperModelOption }) {
  if (opt.capability === 'ok' || opt.capability === 'notDownloaded') return null
  const insufficient = opt.capability === 'insufficientMemory'
  return (
    <span className="flex items-start gap-1.5 text-xs text-muted-foreground">
      <CircleAlert aria-hidden className="mt-px size-3.5 shrink-0" />
      <span>{opt.capability_hint ?? (insufficient ? 'Not enough free memory.' : 'Low on free memory.')}</span>
    </span>
  )
}

/** Confirms removal of a writable model copy. Errors stay in the dialog so
 *  the user sees them without losing the action they were taking. */
function DeleteModelButton({
  model,
  label,
  size,
  downloading,
  onDelete,
}: {
  model: string
  label: string
  size?: string
  downloading: boolean
  onDelete: (file: string) => Promise<void>
}) {
  const [open, setOpen] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const confirm = async () => {
    setDeleting(true)
    setError(null)
    try {
      await onDelete(model)
      setOpen(false)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setDeleting(false)
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (deleting) return
        setOpen(nextOpen)
      }}
    >
      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={downloading}
        aria-label={`Delete ${label} model`}
        onClick={() => {
          setError(null)
          setOpen(true)
        }}
        className="gap-1.5 text-destructive hover:text-destructive"
      >
        <Trash2 aria-hidden className="size-3.5" />
        Delete
      </Button>
      <DialogContent showCloseButton={!deleting} className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Delete {label}?</DialogTitle>
          <DialogDescription>
            Removes the downloaded copy{size ? ` (${size})` : ''} from this device. You can
            download it again later. If this is the active model, Diarvox will fall back to
            another available model.
          </DialogDescription>
        </DialogHeader>
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            autoFocus
            disabled={deleting}
            onClick={() => setOpen(false)}
          >
            Cancel
          </Button>
          <Button
            type="button"
            variant="destructive"
            disabled={deleting}
            aria-busy={deleting}
            onClick={() => void confirm()}
          >
            {deleting ? 'Deleting…' : 'Delete model'}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function ModelRadioRow({
  opt,
  downloaded,
  downloading,
  capability,
  isLocal,
  bundled,
  canDelete,
}: {
  opt: WhisperModelOption
  downloaded: boolean
  downloading: boolean
  capability?: WhisperModelOption['capability']
  isLocal: boolean
  bundled: boolean
  canDelete: boolean
}) {
  const meta = isLocal ? [opt.params, opt.size, opt.hint].filter(Boolean).join(' · ') : undefined
  const status = modelStatusLabel(downloaded, downloading, capability, bundled, canDelete)
  return (
    <DropdownMenuRadioItem value={opt.value}>
      <div className="flex min-w-0 items-start justify-between gap-3">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate font-medium">{opt.label}</span>
          {meta && <span className="truncate text-xs text-muted-foreground">{meta}</span>}
        </div>
        {isLocal && <span className="shrink-0 pt-0.5 text-xs text-muted-foreground">{status}</span>}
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
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={isDownloading === whisperModel}
          aria-label={`Download ${currentLabel}`}
          onClick={() => onDownloadModel?.(whisperModel)}
          className="gap-1.5"
        >
          <Download className="size-3.5" />
          {isDownloading === whisperModel ? 'Downloading…' : 'Download'}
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
    </div>
  )
}

function ModelMeta({
  model,
  className,
}: {
  model: WhisperModelOption
  className: string
}) {
  if (!model.params || !model.size) return null
  return (
    <span className={className}>
      {model.params} · {model.size}
    </span>
  )
}

function ModelHeader({
  isLocal,
  isDownloaded,
  isBundled,
  canDelete,
  refreshing,
  onRefresh,
}: {
  isLocal: boolean
  isDownloaded: boolean
  isBundled: boolean
  canDelete: boolean
  refreshing: boolean
  onRefresh: () => void
}) {
  const included = isLocal && isBundled && !canDelete
  const status = isLocal
    ? included
      ? 'Included'
      : isDownloaded
        ? 'Downloaded'
        : 'Download needed'
    : 'No download'
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Label htmlFor="whisperModel" className="flex items-center gap-2">
        <Cpu className="size-4 text-muted-foreground" />
        Model
        <Badge
          variant={isLocal && isDownloaded && !included ? 'secondary' : 'outline'}
          className="text-xs"
        >
          {status}
        </Badge>
      </Label>
      <InfoTip label="Model" description={whisperModelHelpText(isLocal)} />
      {!isLocal && (
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-label="Refresh available models"
          title="Refresh available models"
          aria-busy={refreshing}
          disabled={refreshing}
          onClick={onRefresh}
          className="ml-auto"
        >
          <RotateCw
            aria-hidden
            data-icon="inline-start"
            className={refreshing ? 'animate-spin motion-reduce:animate-none' : undefined}
          />
          Refresh
        </Button>
      )}
    </div>
  )
}

function ModelPicker({
  current,
  models,
  whisperProvider,
  whisperModel,
  onWhisperModelChange,
  whisperModels,
  isLocal,
  isDownloading,
}: {
  current: WhisperModelOption
  models: WhisperModelOption[]
  whisperProvider: string
  whisperModel: string
  onWhisperModelChange?: (m: string) => void
  whisperModels: WhisperModelOption[]
  isLocal: boolean
  isDownloading: string | null
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        id="whisperModel"
        render={
          <Button variant="outline" className="w-full justify-between gap-2 font-normal">
            <span className="flex min-w-0 items-center gap-2">
              <span className="truncate font-medium">{current.label}</span>
              {isLocal && (
                <ModelMeta
                  model={current}
                  className="shrink-0 text-xs text-muted-foreground"
                />
              )}
            </span>
            <ChevronDown className="size-4 shrink-0 opacity-50" />
          </Button>
        }
      />
      <DropdownMenuContent align="start" className="p-0">
        <div className="p-1 pb-0">
          <DropdownMenuGroup>
            <DropdownMenuLabel>
              {isLocal ? 'Local models' : `Models for ${whisperProvider}`}
            </DropdownMenuLabel>
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
        </div>
        <ScrollArea viewportClassName="max-h-80">
          <div className="p-1">
            <DropdownMenuRadioGroup
              value={whisperModel}
              onValueChange={(v) => {
                if (v) onWhisperModelChange?.(v)
              }}
            >
              {models.map((opt) => {
                const info = isLocal
                  ? whisperModels.find((model) => model.value === opt.value)
                  : undefined
                return (
                  <ModelRadioRow
                    key={opt.value}
                    opt={opt}
                    downloaded={isLocal ? (info?.is_downloaded ?? false) : true}
                    downloading={isDownloading === opt.value}
                    capability={info?.capability}
                    isLocal={isLocal}
                    bundled={info?.is_bundled ?? false}
                    canDelete={info?.can_delete ?? false}
                  />
                )
              })}
            </DropdownMenuRadioGroup>
          </div>
        </ScrollArea>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function ModelAttentionCard({
  needsAttention,
  current,
  isLocal,
  isDownloaded,
  modelInfo,
  whisperModel,
  isDownloading,
  downloadProgress,
  onDownloadModel,
}: {
  needsAttention: boolean
  current: WhisperModelOption
  isLocal: boolean
  isDownloaded: boolean
  modelInfo: WhisperModelOption | undefined
  whisperModel: string
  isDownloading: string | null
  downloadProgress: Record<string, { downloaded: number; total: number }>
  onDownloadModel?: (file: string) => void
}) {
  if (!needsAttention) return null

  return (
    <div className="grid gap-2 rounded-lg border bg-muted/30 p-3">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <span className="text-sm font-medium">{current.label}</span>
        {isLocal && (
          <ModelMeta
            model={current}
            className="text-xs text-muted-foreground"
          />
        )}
      </div>
      {isLocal && current.hint && (
        <p className="text-xs text-muted-foreground">{current.hint}</p>
      )}
      {!isDownloaded && (
        <DownloadStatus
          whisperModel={whisperModel}
          currentLabel={current.label}
          currentSize={current.size}
          isDownloading={isDownloading}
          progress={downloadProgress[whisperModel]}
          onDownloadModel={onDownloadModel}
        />
      )}
      {isDownloaded && modelInfo && <CapabilityNote opt={modelInfo} />}
    </div>
  )
}

export function ModelSection({
  whisperProvider,
  whisperModel,
  onWhisperModelChange,
  whisperModels = NO_WHISPER_MODELS,
  onDownloadModel,
  onDeleteModel,
  downloadProgress = NO_DOWNLOAD_PROGRESS,
  isDownloading = null,
}: WhisperModelControlProps & {
  whisperProvider: string
}) {
  const isLocal = whisperProvider === 'local'
  const cloud = useCloudSttModels(whisperProvider)
  const models = isLocal
    ? getWhisperModelOptions(whisperProvider, whisperModels)
    : mergeCloudModelOptions(whisperProvider, cloud.models)
  const modelInfo = isLocal
    ? whisperModels.find((model) => model.value === whisperModel)
    : undefined
  const current = getCurrentWhisperModel(models, modelInfo, whisperModel)
  const isDownloaded = isLocal ? (modelInfo?.is_downloaded ?? false) : true
  const isBundled = isLocal && (modelInfo?.is_bundled ?? false)
  const canDelete = isLocal && (modelInfo?.can_delete ?? false)
  const needsAttention = whisperModelNeedsAttention(
    isLocal,
    isDownloaded,
    modelInfo,
  )

  return (
    <div className="grid gap-2">
      <ModelHeader
        isLocal={isLocal}
        isDownloaded={isDownloaded}
        isBundled={isBundled}
        canDelete={canDelete}
        refreshing={cloud.loading}
        onRefresh={() => void cloud.refresh()}
      />
      <ModelPicker
        current={current}
        models={models}
        whisperProvider={whisperProvider}
        whisperModel={whisperModel}
        onWhisperModelChange={onWhisperModelChange}
        whisperModels={whisperModels}
        isLocal={isLocal}
        isDownloading={isDownloading}
      />
      {!isLocal && cloud.error && (
        <span className="text-xs text-muted-foreground">
          Could not refresh the model list: {cloud.error}
        </span>
      )}
      <ModelAttentionCard
        needsAttention={needsAttention}
        current={current}
        isLocal={isLocal}
        isDownloaded={isDownloaded}
        modelInfo={modelInfo}
        whisperModel={whisperModel}
        isDownloading={isDownloading}
        downloadProgress={downloadProgress}
        onDownloadModel={onDownloadModel}
      />
      {isLocal && (
        <LocalModelTest
          key={whisperModel}
          model={whisperModel}
          downloaded={isDownloaded}
          downloading={isDownloading === whisperModel}
          action={
            isDownloaded && canDelete && onDeleteModel ? (
              <DeleteModelButton
                model={whisperModel}
                label={current.label}
                size={current.size}
                downloading={isDownloading === whisperModel}
                onDelete={onDeleteModel}
              />
            ) : undefined
          }
        />
      )}
    </div>
  )
}
