'use client'

import { useState } from 'react'
import { ChevronDown } from 'lucide-react'
import { Button } from '@/components/ui/button'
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
import { Input } from '@/components/ui/input'
import { ScrollArea } from '@/components/ui/scroll-area'

export type OptionItem = {
  value: string
  label: string
  hint: string
}

export type OptionGroup = {
  label: string
  options: OptionItem[]
}

function matchesQuery(option: OptionItem, query: string): boolean {
  const normalized = query.trim().toLowerCase()
  if (!normalized) return true
  return (
    option.label.toLowerCase().includes(normalized) ||
    option.value.toLowerCase().includes(normalized)
  )
}

export function OptionDropdown({
  id,
  menuLabel,
  value,
  options,
  groups,
  scrollable = false,
  searchable = false,
  onChange,
}: {
  id: string
  menuLabel: string
  value: string
  options: OptionItem[]
  groups?: OptionGroup[]
  scrollable?: boolean
  searchable?: boolean
  onChange: (value: string) => void
}) {
  const [query, setQuery] = useState('')
  const visibleOptions = options.filter((option) => matchesQuery(option, query))
  const visibleGroups = groups
    ?.map((group) => ({
      ...group,
      options: group.options.filter((option) => matchesQuery(option, query)),
    }))
    .filter((group) => group.options.length > 0)

  const renderItem = (option: OptionItem) => (
    <DropdownMenuRadioItem
      key={option.value}
      value={option.value}
      className="gap-2"
    >
      <div className="flex min-w-0 flex-col items-start">
        <span className="max-w-full truncate font-medium">{option.label}</span>
        <span className="max-w-full truncate text-xs text-muted-foreground">
          {option.hint}
        </span>
      </div>
    </DropdownMenuRadioItem>
  )

  const empty = visibleGroups ? visibleGroups.length === 0 : visibleOptions.length === 0

  const optionsList = (
    <DropdownMenuRadioGroup
      value={value}
      onValueChange={(next) => {
        if (next) onChange(next)
      }}
    >
      {visibleGroups
        ? visibleGroups.map((group, index) => (
            <DropdownMenuGroup key={group.label}>
              {index > 0 && <DropdownMenuSeparator />}
              <DropdownMenuLabel>{group.label}</DropdownMenuLabel>
              {group.options.map(renderItem)}
            </DropdownMenuGroup>
          ))
        : visibleOptions.map(renderItem)}
    </DropdownMenuRadioGroup>
  )

  return (
    <DropdownMenu
      onOpenChange={(open) => {
        if (!open) setQuery('')
      }}
    >
      <DropdownMenuTrigger
        id={id}
        render={
          <Button variant="outline" className="w-full justify-between font-normal">
            <span className="truncate font-medium">
              {options.find((option) => option.value === value)?.label ?? value}
            </span>
            <ChevronDown className="size-4 shrink-0 opacity-50" />
          </Button>
        }
      />
      <DropdownMenuContent align="start">
        {searchable && (
          <div className="p-1">
            <Input
              autoFocus
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Escape') return
                if (event.key.length === 1 || event.key === 'Backspace') {
                  event.stopPropagation()
                }
              }}
              placeholder="Search"
              aria-label={`Search ${menuLabel.toLowerCase()}`}
              autoComplete="off"
              spellCheck={false}
            />
          </div>
        )}
        <DropdownMenuGroup>
          <DropdownMenuLabel>{menuLabel}</DropdownMenuLabel>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        {empty ? (
          <p className="px-2 py-3 text-sm text-muted-foreground">No matches.</p>
        ) : scrollable ? (
          <ScrollArea viewportClassName="max-h-[calc(var(--available-height)_-_7rem)]">
            {optionsList}
          </ScrollArea>
        ) : (
          optionsList
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
