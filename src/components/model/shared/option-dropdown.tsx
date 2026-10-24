'use client'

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
import { ScrollArea } from '@/components/ui/scroll-area'

export type OptionItem = {
  value: string
  label: string
  hint: string
}

export function OptionDropdown({
  id,
  menuLabel,
  value,
  options,
  scrollable = false,
  onChange,
}: {
  id: string
  menuLabel: string
  value: string
  options: OptionItem[]
  scrollable?: boolean
  onChange: (value: string) => void
}) {
  const optionsList = (
    <DropdownMenuRadioGroup
      value={value}
      onValueChange={(v) => {
        if (v) onChange(v)
      }}
    >
      {options.map((opt) => (
        <DropdownMenuRadioItem key={opt.value} value={opt.value} className="gap-2">
          <div className="flex flex-col items-start">
            <span className="font-medium">{opt.label}</span>
            <span className="text-xs text-muted-foreground">{opt.hint}</span>
          </div>
        </DropdownMenuRadioItem>
      ))}
    </DropdownMenuRadioGroup>
  )

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        id={id}
        render={
          <Button variant="outline" className="w-full justify-between font-normal">
            <span className="font-medium">
              {options.find((o) => o.value === value)?.label ?? value}
            </span>
            <ChevronDown className="size-4 shrink-0 opacity-50" />
          </Button>
        }
      />
      <DropdownMenuContent align="start">
        <DropdownMenuGroup>
          <DropdownMenuLabel>{menuLabel}</DropdownMenuLabel>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        {scrollable ? (
          <ScrollArea viewportClassName="max-h-[calc(var(--available-height)_-_3.5rem)]">
            {optionsList}
          </ScrollArea>
        ) : (
          optionsList
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

