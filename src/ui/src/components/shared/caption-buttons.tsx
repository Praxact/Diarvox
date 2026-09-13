import { Copy, Minus, Square, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { useWindowControls } from '@/hooks/use-window-controls'
import { cn } from '@/lib/utils'

type WindowControlsProps = {
  className?: string
}

export function WindowControls({ className }: WindowControlsProps) {
  const { isTauriEnv, isMaximized, handleMinimize, handleToggleMaximize, handleClose } =
    useWindowControls()

  if (!isTauriEnv) return null

  const toggleLabel = isMaximized ? 'Restore' : 'Maximize'

  return (
    <div
      className={cn('flex items-center gap-1 rounded-md border border-border p-0.5', className)}
      data-tauri-drag-region="false"
    >
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label="Minimize"
        onClick={handleMinimize}
        className="text-muted-foreground"
      >
        <Minus />
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={toggleLabel}
        onClick={handleToggleMaximize}
        className="text-muted-foreground"
      >
        {isMaximized ? <Copy /> : <Square />}
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label="Close"
        onClick={handleClose}
        className="text-muted-foreground hover:bg-destructive hover:text-white dark:hover:bg-destructive"
      >
        <X />
      </Button>
    </div>
  )
}
