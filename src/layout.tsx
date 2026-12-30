import { useEffect, useMemo, useState } from 'react'
import { SidebarInset, SidebarProvider } from '@/components/ui/sidebar'
import { AppSidebar } from '@/components/shared/app-sidebar'
import { MainHeader } from '@/components/shared/main-header'
import { UnsavedChangesDialog } from '@/components/shared/unsaved-changes-dialog'
import { UpdateBanner } from '@/components/shared/update-banner'
import DashboardPage from '@/pages/dashboard'
import GeneralPage from '@/pages/general'
import HistoryPage from '@/pages/history'
import VisualizerPage from '@/pages/visualizer'
import ModelsPage from '@/pages/models'
import MeetingPage from '@/pages/meeting'
import WorkspacePage from '@/pages/workspace'
import { DEFAULT_SETTINGS, getSettings, saveSettings } from '@/lib/tauri'
import type { DictationSettings } from '@/lib/tauri'
import { useIsMobile } from '@/hooks/use-breakpoint'
import { useMicDevices } from '@/hooks/use-mic-devices'
import { useUpdateCheck } from '@/hooks/use-update-check'
import { ScrollArea } from '@/components/ui/scroll-area'

export default function Root() {
  const [route, setRoute] = useState<string>(() => {
    const p = window.location.pathname || '/'
    return p === '/' ? '/dashboard' : p
  })
  const [settings, setSettings] = useState<DictationSettings>(DEFAULT_SETTINGS as unknown as DictationSettings)
  const [savedSettings, setSavedSettings] = useState<DictationSettings>(DEFAULT_SETTINGS as unknown as DictationSettings)
  const [isLoaded, setIsLoaded] = useState(false)
  const [isSaving, setIsSaving] = useState(false)
  // Page we were asked to go to, held while the unsaved-changes dialog is up.
  const [pendingPath, setPendingPath] = useState<string | null>(null)
  // Below the sidebar breakpoint the sidebar is a locked icon rail —
  // never the Sheet overlay (see ui/sidebar).
  const isNarrow = useIsMobile()
  const [sidebarOpen, setSidebarOpen] = useState(true)

  const {
    devices: micDevices,
    isRefreshing: isRefreshingMicDevices,
    refresh: refreshMicDevices,
  } = useMicDevices({ enabled: route === '/general' })

  const {
    result: updateResult,
    status: updateStatus,
    error: updateError,
    dismissedVersion,
    check: checkUpdate,
    dismiss: dismissUpdate,
  } = useUpdateCheck()

  // Load persisted settings once (Tauri invoke; browser falls back)
  useEffect(() => {
    let cancelled = false
    getSettings()
      .then((s) => {
        if (cancelled) return
        const loaded = s as unknown as DictationSettings
        setSettings(loaded)
        setSavedSettings(loaded)
      })
      .catch((error: unknown) => {
        console.error('failed to load settings', error)
      })
      .finally(() => {
        if (!cancelled) setIsLoaded(true)
      })
    return () => {
      cancelled = true
    }
  }, [])

  const hasChanges = useMemo(
    () => isLoaded && JSON.stringify(settings) !== JSON.stringify(savedSettings),
    [isLoaded, savedSettings, settings],
  )

  useEffect(() => {
    const onPop = () => {
      const target = window.location.pathname || '/'
      if (hasChanges) {
        // The browser already moved the URL. Put it back so cancelling leaves the
        // user exactly where they were, then ask about the page they wanted.
        window.history.pushState({}, '', route)
        setPendingPath(target)
        return
      }
      setRoute(target)
    }
    window.addEventListener('popstate', onPop)
    return () => window.removeEventListener('popstate', onPop)
  }, [hasChanges, route])

  const commitNavigation = (path: string) => {
    if (window.location.pathname !== path) {
      window.history.pushState({}, '', path)
      setRoute(path)
    }
  }

  const navigate = (path: string) => {
    if (path === route) return
    if (hasChanges) {
      setPendingPath(path)
      return
    }
    commitNavigation(path)
  }

  const update = <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => {
    setSettings((s) => ({ ...s, [key]: value }))
  }

  const handleSave = async (): Promise<boolean> => {
    setIsSaving(true)
    try {
      const saved = await saveSettings(settings as unknown as never)
      // The backend may preserve fields updated outside this form, such as the
      // overlay position. Use its canonical result for both snapshots so Save
      // does not immediately become dirty again after a successful write.
      const persisted = saved as unknown as DictationSettings
      setSettings(persisted)
      setSavedSettings(persisted)
      return true
    } catch (error) {
      console.error('save failed', error)
      return false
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
            hotkeyMode: defaults.hotkeyMode,
            micDeviceId: defaults.micDeviceId,
            launchAtStartup: defaults.launchAtStartup,
            restoreClipboard: defaults.restoreClipboard,
          }
        case '/models':
          return {
            dtype: defaults.dtype,
            maxTokens: defaults.maxTokens,
            llmCleanupEnabled: defaults.llmCleanupEnabled,
            llmProvider: defaults.llmProvider,
            llmModel: defaults.llmModel,
            llmBaseUrl: defaults.llmBaseUrl,
            llmPrompt: defaults.llmPrompt,
            llmMaxTokens: defaults.llmMaxTokens,
            llmTemperature: defaults.llmTemperature,
            initialPrompt: defaults.initialPrompt,
            whisperModel: defaults.whisperModel,
            whisperProvider: defaults.whisperProvider,
            compute: defaults.compute,
          }
        case '/visualizer':
          return {
            visualizerColor: defaults.visualizerColor,
            visualizerBackground: defaults.visualizerBackground,
            gradientColors: defaults.gradientColors,
            gradientMode: defaults.gradientMode,
            gradientSolidColor: defaults.gradientSolidColor,
          }
        default:
          return {}
      }
    })()
    setSettings((s) => ({ ...s, ...perPageDefaults }))
  }



  // Unsaved-changes guard: each choice ends the same way, only the settings differ.
  const resumePendingNavigation = () => {
    const target = pendingPath
    setPendingPath(null)
    if (target) commitNavigation(target)
  }

  const handleGuardSave = async () => {
    // If the write failed the edits are still only in memory, so stay put and
    // let the error surface rather than navigating away and losing them.
    if (await handleSave()) resumePendingNavigation()
  }

  const handleGuardDontSave = () => {
    // Back to the last persisted snapshot, not to defaults - resetting to
    // defaults is the separate Reset action in the header.
    setSettings(savedSettings)
    resumePendingNavigation()
  }

  const handleGuardCancel = () => setPendingPath(null)

  return (
    <SidebarProvider
      open={isNarrow ? false : sidebarOpen}
      onOpenChange={setSidebarOpen}
      className="h-svh overflow-hidden"
    >
      <AppSidebar
        activeRoute={route}
        onNavigate={navigate}
        hasUpdate={Boolean(updateResult?.updateAvailable)}
      />
      <SidebarInset className="min-h-0 overflow-hidden">
        <MainHeader
          route={route}
          isLoaded={isLoaded}
          hasChanges={hasChanges}
          isSaving={isSaving}
          onReset={() => void handleReset()}
          onSave={() => void handleSave()}
        />
        <UpdateBanner
          update={updateResult}
          dismissedVersion={dismissedVersion}
          onDismiss={dismissUpdate}
        />
        <ScrollArea key={route} className="min-h-0 flex-1" viewportClassName="h-full w-full overscroll-none">
          <div className="flex w-full min-w-0 flex-col overflow-x-hidden">
            {(() => {
              switch (route) {
                case '/dashboard':
                  return <DashboardPage />
                case '/general':
                  return (
                    <GeneralPage
                      settings={settings}
                      onUpdate={update}
                      micDevices={micDevices}
                      isRefreshingMicDevices={isRefreshingMicDevices}
                      onRefreshMicDevices={refreshMicDevices}
                      update={updateResult}
                      updateStatus={updateStatus}
                      updateError={updateError}
                      onCheckUpdate={checkUpdate}
                    />
                  )
                case '/visualizer':
                  return <VisualizerPage settings={settings} onUpdate={update} />
                case '/models':
                  return <ModelsPage settings={settings} onUpdate={update} />
                case '/workspace':
                  return <WorkspacePage />
                case '/meeting':
                  return <MeetingPage />
                case '/history':
                  return <HistoryPage />
                default:
                  return <DashboardPage />
              }
            })()}
          </div>
        </ScrollArea>
      </SidebarInset>
      <UnsavedChangesDialog
        open={pendingPath !== null}
        isSaving={isSaving}
        onSave={() => void handleGuardSave()}
        onDontSave={handleGuardDontSave}
        onCancel={handleGuardCancel}
      />
    </SidebarProvider>
  )
}
