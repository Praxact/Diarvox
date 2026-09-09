import { useEffect, useState } from 'react'
import {
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
} from '@/components/ui/sidebar'
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
  BreadcrumbSeparator,
} from '@/components/ui/breadcrumb'
import { AppSidebar } from '@/components/shared/app-sidebar'
import GeneralPage from '@/pages/general'
import VisualizerPage from '@/pages/visualizer'
import ModelsPage from '@/pages/models'
import { DEFAULT_SETTINGS, getSettings, saveSettings, getDevices } from '@/lib/tauri'
import type { DictationSettings } from '@/lib/tauri'
import { useTheme } from '@/components/shared/theme-provider'
import { Button } from '@/components/ui/button'
import { Moon, RotateCcw, Save, Sun } from 'lucide-react'

export default function Root() {
  const { theme, setTheme } = useTheme()
  const [route, setRoute] = useState<string>(window.location.pathname || '/')
  const [settings, setSettings] = useState<DictationSettings>(DEFAULT_SETTINGS as unknown as DictationSettings)
  const [hasChanges, setHasChanges] = useState(false)
  const [micDevices, setMicDevices] = useState<{ id: string; label: string }[]>([])
  const [isSaving, setIsSaving] = useState(false)

  useEffect(() => {
    const onPop = () => setRoute(window.location.pathname || '/')
    window.addEventListener('popstate', onPop)
    return () => window.removeEventListener('popstate', onPop)
  }, [])

  const navigate = (path: string) => {
    if (window.location.pathname !== path) {
      window.history.pushState({}, '', path)
      setRoute(path)
    }
  }

  // Load persisted settings + devices once (Tauri invoke; browser falls back)
  useEffect(() => {
    getSettings().then((s) => setSettings(s as unknown as DictationSettings))
    getDevices().then((names) => setMicDevices(names.map((n) => ({ id: n, label: n }))))
  }, [])

  const update = <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => {
    setSettings((s) => ({ ...s, [key]: value }))
    setHasChanges(true)
  }

  const handleSave = async () => {
    setIsSaving(true)
    try {
      await saveSettings(settings as unknown as never)
      setHasChanges(false)
    } catch (e) {
      console.error('save failed', e)
    } finally {
      setIsSaving(false)
    }
  }

  const handleReset = async () => {
    const defaults = DEFAULT_SETTINGS as unknown as DictationSettings
    const perPageDefaults: Partial<DictationSettings> = (() => {
      switch (route) {
        case '/general':
          return {
            hotkey: defaults.hotkey,
            language: defaults.language,
            micDeviceId: defaults.micDeviceId,
            launchAtStartup: defaults.launchAtStartup,
            restoreClipboard: defaults.restoreClipboard,
          }
        case '/models':
          return {
            dtype: defaults.dtype,
            maxTokens: defaults.maxTokens,
            initialPrompt: defaults.initialPrompt,
            whisperModel: defaults.whisperModel,
            whisperProvider: defaults.whisperProvider,
          }
        case '/visualizer':
          return {
            visualizerColor: defaults.visualizerColor,
            visualizerBackground: defaults.visualizerBackground,
          }
        default:
          return {}
      }
    })()
    setSettings((s) => ({ ...s, ...perPageDefaults }))
    setHasChanges(true)
  }

  const titleFor = (path: string) => {
    switch (path) {
      case '/general':
        return 'General'
      case '/models':
        return 'Models'
      case '/visualizer':
        return 'Visualizer'
      default:
        return 'General'
    }
  }

  return (
    <SidebarProvider>
      <AppSidebar activeRoute={route} onNavigate={navigate} />
      <SidebarInset>
        <header className="sticky top-0 z-10 flex h-16 shrink-0 items-center gap-2 border-b bg-background px-4">
          <SidebarTrigger className="-ml-1" />
          <Breadcrumb>
            <BreadcrumbList>
              <BreadcrumbItem className="hidden md:block">
                <BreadcrumbLink href="#">Dictation</BreadcrumbLink>
              </BreadcrumbItem>
              <BreadcrumbSeparator className="hidden md:block" />
              <BreadcrumbItem>
                <BreadcrumbPage>{titleFor(route)}</BreadcrumbPage>
              </BreadcrumbItem>
            </BreadcrumbList>
          </Breadcrumb>
          <div className="ml-auto flex items-center gap-2">
            <Button
              variant="ghost"
              size="sm"
              onClick={handleReset}
              className="gap-1.5"
              aria-label="Reset to defaults"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">Reset</span>
            </Button>
            <Button
              size="sm"
              onClick={handleSave}
              disabled={!hasChanges || isSaving}
              className="gap-1.5"
              aria-label="Save settings"
            >
              <Save className="h-3.5 w-3.5" />
              {isSaving ? 'Saving...' : hasChanges ? 'Save' : 'Saved'}
            </Button>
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
              <Sun className="h-[1.2rem] w-[1.2rem] rotate-0 scale-100 transition-all dark:-rotate-90 dark:scale-0" />
              <Moon className="absolute h-[1.2rem] w-[1.2rem] rotate-90 scale-0 transition-all dark:rotate-0 dark:scale-100" />
              <span className="sr-only">Toggle theme</span>
            </Button>
          </div>
        </header>
        <div className="flex flex-1 flex-col min-w-0 overflow-x-hidden">
          {(() => {
            switch (route) {
              case '/general':
                return <GeneralPage settings={settings} onUpdate={update} micDevices={micDevices} />
              case '/visualizer':
                return <VisualizerPage settings={settings} onUpdate={update} />
              case '/models':
                return <ModelsPage settings={settings} onUpdate={update} />
              default:
                return <GeneralPage settings={settings} onUpdate={update} micDevices={micDevices} />
            }
          })()}
        </div>
      </SidebarInset>
    </SidebarProvider>
  )
}
