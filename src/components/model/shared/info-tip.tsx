'use client'

import { Info } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { TooltipTip } from '@/components/ui/tooltip'

export function InfoTip({ label, description }: { label: string; description: string }) {
  return (
    <TooltipTip label={description}>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        aria-label={`About ${label}`}
        className="text-muted-foreground"
      >
        <Info aria-hidden />
      </Button>
    </TooltipTip>
  )
}
