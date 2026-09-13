import { SidebarTrigger } from '@/components/ui/sidebar'
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
  BreadcrumbSeparator,
} from '@/components/ui/breadcrumb'
import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '@/components/ui/tooltip'
import { WindowControls } from '@/components/shared/caption-buttons'
import { useTheme } from '@/components/shared/theme-provider'
import { useWindowControls } from '@/hooks/use-window-controls'
import { Moon, RotateCcw, Save, Sun } from 'lucide-react'

function titleForPath(path: string) {
  switch (path) {
    case '/dashboard':
      return 'Dashboard'
    case '/general':
      return 'General'
    case '/models':
      return 'Models'
    case '/visualizer':
      return 'Visualizer'
    case '/workspace':
      return 'Workspace'
    default:
      return 'Dashboard'
  }
}

type MainHeaderProps = {
  route: string
  isLoaded: boolean
  hasChanges: boolean
  isSaving: boolean
  onReset: () => void
  onSave: () => void
}

export function MainHeader({
  route,
  isLoaded,
  hasChanges,
  isSaving,
  onReset,
  onSave,
}: MainHeaderProps) {
  const { theme, setTheme } = useTheme()
  const { handleToggleMaximize } = useWindowControls()

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={(event) => {
        if ((event.target as HTMLElement).closest('button, a, input')) return
        handleToggleMaximize()
      }}
      className="sticky top-0 z-10 flex h-16 shrink-0 select-none items-center gap-2 border-b bg-background px-4"
    >
      <div className="flex items-center gap-2" data-tauri-drag-region="false">
        <SidebarTrigger className="-ml-1" />
        <Breadcrumb>
          <BreadcrumbList>
            <BreadcrumbItem className="hidden md:block">
              <BreadcrumbLink href="#">Dictation</BreadcrumbLink>
            </BreadcrumbItem>
            <BreadcrumbSeparator className="hidden md:block" />
            <BreadcrumbItem>
              <BreadcrumbPage>{titleForPath(route)}</BreadcrumbPage>
            </BreadcrumbItem>
          </BreadcrumbList>
        </Breadcrumb>
      </div>
      <div className="ml-auto flex items-center gap-2" data-tauri-drag-region="false">
        <TooltipProvider>
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={onReset}
                  className="gap-1.5"
                  aria-label="Reset to defaults"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  <span className="hidden sm:inline">Reset</span>
                </Button>
              }
            />
            <TooltipContent side="bottom">Reset to defaults</TooltipContent>
          </Tooltip>
          <Tooltip>
            <TooltipTrigger
              render={
                <span className="inline-flex">
                  <Button
                    size="sm"
                    onClick={onSave}
                    disabled={!isLoaded || !hasChanges || isSaving}
                    className="gap-1.5"
                    aria-label="Save settings"
                  >
                    <Save className="h-3.5 w-3.5" />
                    {isSaving ? 'Saving...' : hasChanges ? 'Save' : 'Saved'}
                  </Button>
                </span>
              }
            />
            <TooltipContent side="bottom">
              {isSaving ? 'Saving…' : hasChanges ? 'Save changes' : 'No unsaved changes'}
            </TooltipContent>
          </Tooltip>
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon"
                  className="relative"
                  aria-label="Toggle theme"
                  onClick={() => {
                    const resolved =
                      theme === 'system'
                        ? window.matchMedia('(prefers-color-scheme: dark)').matches
                          ? 'dark'
                          : 'light'
                        : theme
                    setTheme(resolved === 'dark' ? 'light' : 'dark')
                  }}
                >
                  <Sun className="h-[1.2rem] w-[1.2rem] rotate-0 opacity-100 transition-transform dark:-rotate-90 dark:opacity-0" />
                  <Moon className="absolute h-[1.2rem] w-[1.2rem] rotate-90 opacity-0 transition-transform dark:rotate-0 dark:opacity-100" />
                  <span className="sr-only">Toggle theme</span>
                </Button>
              }
            />
            <TooltipContent side="bottom">Toggle theme</TooltipContent>
          </Tooltip>
        </TooltipProvider>
      </div>
      <WindowControls className="-mr-2" />
    </header>
  )
}
