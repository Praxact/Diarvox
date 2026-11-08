"use client"

import type { ReactNode } from "react"
import { AudioLines, Mic, Volume2 } from "lucide-react"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { cn } from "@/lib/utils"

const METER_MAX = 100

type MeterProps = {
  label: string
  value: number
  icon: ReactNode
}

function Meter({ label, value, icon }: MeterProps) {
  const percent = Math.round(Math.min(1, Math.max(0, value)) * METER_MAX)
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center justify-between gap-2 text-xs">
        <span className="flex items-center gap-1.5 font-medium">
          {icon}
          {label}
        </span>
        <span className="tabular-nums text-muted-foreground">{percent}%</span>
      </div>
      <div
        role="meter"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={METER_MAX}
        aria-valuenow={percent}
        aria-valuetext={`${percent} percent`}
        className="h-2 w-full overflow-hidden rounded-full bg-muted"
      >
        <div
          className="h-full rounded-full bg-primary transition-[width] duration-75 ease-out"
          style={{ width: `${percent}%` }}
        />
      </div>
    </div>
  )
}

/** Two independent capture meters. They never share a value or a bar. */
export function LevelMeters({
  system,
  mic,
  active,
  className,
}: {
  system: number
  mic: number
  active: boolean
  className?: string
}) {
  return (
    <Card className={cn(className)}>
      <CardHeader>
        <CardTitle className="flex items-center gap-2 text-base">
          <AudioLines className="size-4 text-muted-foreground" />
          Channel levels
        </CardTitle>
        <CardDescription>
          Them and You are captured separately, then merged only at the text
          level.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-5">
        <Meter
          label="Them (system audio)"
          value={system}
          icon={<Volume2 className="size-3.5 text-muted-foreground" />}
        />
        <Meter
          label="You (microphone)"
          value={mic}
          icon={<Mic className="size-3.5 text-muted-foreground" />}
        />
        {!active && (
          <p className="text-xs text-muted-foreground">
            Meters move once capture starts.
          </p>
        )}
      </CardContent>
    </Card>
  )
}
