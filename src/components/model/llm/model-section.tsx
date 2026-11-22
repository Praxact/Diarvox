'use client'

import { useRef, useState } from 'react'
import { Autocomplete } from '@base-ui/react/autocomplete'
import { Check, ChevronDown, Cpu } from 'lucide-react'
import { InfoTip } from '@/components/shared/info-tip'
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from '@/components/ui/input-group'
import { Label } from '@/components/ui/label'
import { ScrollArea } from '@/components/ui/scroll-area'
import type { LlmModelOption, LlmProviderOption } from '@/lib/tauri'
import { isAzureProvider, providerLabel } from './options'

const EMPTY_MODELS: LlmModelOption[] = []

export function ModelSection({
  provider,
  model,
  models = EMPTY_MODELS,
  onModelChange,
}: {
  provider: LlmProviderOption
  model: string
  models?: LlmModelOption[]
  onModelChange?: (model: string) => void
}) {
  const anchorRef = useRef<HTMLDivElement>(null)
  // The value the field held when the list opened. Clicking a filled field
  // shows the whole catalog instead of filtering to the current model.
  const [valueAtOpen, setValueAtOpen] = useState<string | null>(null)
  const azure = isAzureProvider(provider)
  const hint = azure
    ? 'Enter the Azure deployment name you configured. Catalog suggestions are model names.'
    : models.length > 0
      ? `Search ${models.length} catalog models or enter any ID ${providerLabel(provider)} accepts.`
      : `Exact model ID for ${providerLabel(provider)}. Any ID the provider accepts works.`

  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor="llmModel" className="flex items-center gap-2">
          <Cpu className="size-4 text-muted-foreground" />
          Model
        </Label>
        <InfoTip label="Model" description={hint} />
      </div>
      <Autocomplete.Root
        items={models}
        value={model}
        onValueChange={(value) => onModelChange?.(value)}
        itemToStringValue={(option) => option.id}
        openOnInputClick
        onOpenChange={(open) => {
          if (open) setValueAtOpen(model)
        }}
        filter={(option, query) => {
          if (query === valueAtOpen) return true
          const normalized = query.trim().toLowerCase()
          return (
            option.id.toLowerCase().includes(normalized) ||
            option.label.toLowerCase().includes(normalized)
          )
        }}
      >
        <InputGroup ref={anchorRef}>
          <Autocomplete.Input
            id="llmModel"
            render={<InputGroupInput className="font-mono text-sm" />}
            placeholder="model-id"
            autoComplete="off"
            spellCheck={false}
            aria-describedby="llmModel-hint"
          />
          {models.length > 0 && (
            <InputGroupAddon align="inline-end">
              <Autocomplete.Trigger
                render={
                  <InputGroupButton
                    size="icon-xs"
                    variant="ghost"
                    aria-label="Show catalog models"
                  >
                    <ChevronDown aria-hidden />
                  </InputGroupButton>
                }
              />
            </InputGroupAddon>
          )}
        </InputGroup>
        {models.length > 0 && (
          <Autocomplete.Portal>
            <Autocomplete.Positioner
              anchor={anchorRef}
              sideOffset={4}
              className="isolate z-50 outline-none"
            >
              <Autocomplete.Popup className="max-h-(--available-height) w-(--anchor-width) origin-(--transform-origin) overflow-hidden rounded-lg bg-popover p-1 text-popover-foreground shadow-md ring-1 ring-foreground/10 animation-duration-100 outline-none data-[side=bottom]:slide-in-from-top-2 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:overflow-hidden data-closed:fade-out-0 data-closed:zoom-out-95">
                <div className="px-2 py-1.5 text-xs font-medium text-muted-foreground">
                  Models for {providerLabel(provider)}
                </div>
                <div className="-mx-1 my-1 h-px bg-border" />
                <ScrollArea viewportClassName="max-h-[calc(var(--available-height)_-_3.5rem)]">
                  <Autocomplete.Empty>
                    <div className="px-2 py-3 text-sm text-muted-foreground">
                      No catalog match. The ID you typed will be used as-is.
                    </div>
                  </Autocomplete.Empty>
                  <Autocomplete.List className="outline-none">
                    {(option: LlmModelOption) => (
                      <Autocomplete.Item
                        key={option.id}
                        value={option}
                        className="relative grid cursor-default grid-cols-[1rem_minmax(0,1fr)] items-start gap-2 rounded-md py-1.5 pr-3 pl-2 text-sm outline-hidden select-none data-highlighted:bg-accent data-highlighted:text-accent-foreground"
                      >
                        <span className="col-start-1 row-start-1 mt-0.5 flex items-center justify-center">
                          {option.id === model && (
                            <Check className="size-4" aria-hidden />
                          )}
                        </span>
                        <span className="col-start-2 row-start-1 flex min-w-0 flex-col">
                          <span className="truncate font-medium">{option.label}</span>
                          <span className="truncate font-mono text-xs text-muted-foreground">
                            {option.id}
                          </span>
                        </span>
                      </Autocomplete.Item>
                    )}
                  </Autocomplete.List>
                </ScrollArea>
              </Autocomplete.Popup>
            </Autocomplete.Positioner>
          </Autocomplete.Portal>
        )}
      </Autocomplete.Root>
      <p id="llmModel-hint" className="sr-only">
        {hint}
      </p>
      {models.length === 0 && !azure && (
        <p className="text-xs text-muted-foreground">
          No models listed — enter an id.
        </p>
      )}
    </div>
  )
}
