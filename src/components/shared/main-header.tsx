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
import { RotateCcw, Save } from 'lucide-react'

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
    case '/meeting':
      return 'Meeting'
    case '/history':
      return 'History'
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
  const showSettingsActions = route === '/general' || route === '/models' || route === '/visualizer'

  return (
    <header className="sticky top-0 z-10 flex h-16 shrink-0 items-center gap-2 border-b bg-background px-4">
      <div className="flex items-center gap-2">
        <SidebarTrigger className="-ml-1" />
        <Breadcrumb>
          <BreadcrumbList>
            <BreadcrumbItem className="hidden md:block">
              <BreadcrumbLink href="#">Diarvox</BreadcrumbLink>
            </BreadcrumbItem>
            <BreadcrumbSeparator className="hidden md:block" />
            <BreadcrumbItem>
              <BreadcrumbPage className="font-mono text-[11px] tracking-[0.12em] uppercase">
                {titleForPath(route)}
              </BreadcrumbPage>
            </BreadcrumbItem>
          </BreadcrumbList>
        </Breadcrumb>
      </div>
      {showSettingsActions && (
        <div className="ml-auto flex items-center gap-2">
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
          </TooltipProvider>
        </div>
      )}
    </header>
  )
}
