"use client"

import { useId } from "react"
import { Info, UserRound, Users } from "lucide-react"
import { Label } from "@/components/ui/label"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { InfoTip } from "@/components/shared/info-tip"
import { useLabelsReady } from "@/hooks/use-labels-ready"
import type { MeetingSpeakerMode } from "@/lib/tauri"
import { cn } from "@/lib/utils"

const OPTIONS = [
  {
    value: "diarized" as const,
    label: "Diarize speaker labels",
    description:
      "You and Speaker 1, 2, 3. Labels each remote voice separately.",
    icon: Users,
  },
  {
    value: "participant" as const,
    label: "Single Participant label",
    description:
      "You and Participant. Skips diarization, so stopping is faster.",
    icon: UserRound,
  },
]

type MeetingSpeakerModeControlProps = {
  value: MeetingSpeakerMode
  disabled: boolean
  error: string | null
  onChange: (mode: MeetingSpeakerMode) => void
}

/** Radio cards for the meeting transcript label mode. The shadcn RadioGroup
 * keeps the set arrow-key navigable and announcement-friendly. */
export function MeetingSpeakerModeControl({
  value,
  disabled,
  error,
  onChange,
}: MeetingSpeakerModeControlProps) {
  const idPrefix = useId()
  const labelAvailability = useLabelsReady()

  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="text-sm font-medium">Speaker labels</legend>
      <RadioGroup
        value={value}
        onValueChange={onChange}
        disabled={disabled}
        aria-label="Speaker labels"
        className="grid gap-2 sm:grid-cols-2"
      >
        {OPTIONS.map((option) => {
          const Icon = option.icon
          const id = `${idPrefix}-${option.value}`
          const unavailable =
            option.value === "diarized" && !labelAvailability.ready
          const optionDisabled = disabled || unavailable
          return (
            <Label
              key={option.value}
              htmlFor={id}
              className={cn(
                "flex cursor-pointer items-start gap-3 rounded-lg border bg-muted/30 p-3 text-sm leading-normal font-normal transition-colors",
                value === option.value && "border-primary bg-primary/5",
                optionDisabled && "cursor-not-allowed opacity-60"
              )}
            >
              <RadioGroupItem
                id={id}
                value={option.value}
                disabled={unavailable}
                className="mt-0.5"
              />
              <span className="flex flex-col gap-1">
                <span className="flex items-center gap-1.5 font-medium">
                  <Icon className="size-3.5 text-muted-foreground" />
                  {option.label}
                  <InfoTip
                    label={option.label}
                    description={option.description}
                  />
                </span>
                {unavailable && (
                  <span className="flex items-start gap-1 text-xs text-amber-700 dark:text-amber-300">
                    <Info className="mt-0.5 size-3 shrink-0" />
                    {labelAvailability.reason ??
                      "Speaker labels are unavailable for the current transcription model."}
                  </span>
                )}
              </span>
            </Label>
          )
        })}
      </RadioGroup>
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
    </fieldset>
  )
}
