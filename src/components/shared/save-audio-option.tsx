"use client"

import { useId } from "react"
import { InfoTip } from "@/components/shared/info-tip"
import { Checkbox } from "@/components/ui/checkbox"
import { Label } from "@/components/ui/label"
import { cn } from "@/lib/utils"

export function SaveAudioOption({
  checked,
  disabled,
  label,
  infoLabel,
  description,
  onChange,
}: {
  checked: boolean
  disabled: boolean
  label: string
  infoLabel: string
  description: string
  onChange: (checked: boolean) => void
}) {
  const id = useId()
  return (
    <div
      className={cn(
        "rounded-lg border p-3 text-sm transition-colors",
        checked ? "border-primary/40 bg-primary/5" : "bg-muted/20",
        disabled && "opacity-70"
      )}
    >
      <div className="flex items-start gap-3">
        <Checkbox
          id={id}
          checked={checked}
          onCheckedChange={(value) => onChange(value === true)}
          disabled={disabled}
          className="mt-0.5"
        />
        <div className="flex min-w-0 items-center gap-1.5">
          <Label
            htmlFor={id}
            className={cn(
              "leading-normal",
              disabled ? "cursor-not-allowed" : "cursor-pointer"
            )}
          >
            {label}
          </Label>
          <InfoTip label={infoLabel} description={description} />
        </div>
      </div>
    </div>
  )
}
