"use client"

// React import removed (new JSX transform)
import { useEffect, useState } from 'react'
import General from '@/components/general/Hotkey'
import Audio from '@/components/general/Audio'
import System from '@/components/general/System'
import { getHealth, type DictationSettings } from '@/lib/tauri'

export default function GeneralPage({
  settings,
  onUpdate,
  micDevices,
}: {
  settings: DictationSettings
  onUpdate: <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => void
  micDevices: { id: string; label: string }[]
}) {
  // The self-test runs in the background at startup, so this arrives late and can
  // change on its own — poll rather than reading it once on mount.
  const [activeCompute, setActiveCompute] = useState<string | undefined>()
  useEffect(() => {
    let cancelled = false
    const read = async () => {
      const health = await getHealth()
      if (!cancelled) setActiveCompute(health?.active_compute ?? undefined)
    }
    void read()
    const timer = setInterval(read, 2000)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [settings.compute])

  return (
    <div className="bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        <General
          hotkey={settings.hotkey}
          onHotkeyChange={(hk) => onUpdate('hotkey', hk)}
          hotkeyMode={settings.hotkeyMode}
          onHotkeyModeChange={(m) => onUpdate('hotkeyMode', m)}
        />

        <Audio
          availableMicDevices={micDevices.length ? micDevices : [{ id: 'default', label: 'Default — System Default (WASAPI)' }]}
          micDeviceId={settings.micDeviceId ?? 'default'}
          onMicChange={(id) => onUpdate('micDeviceId', id === 'default' ? null as unknown as string : id)}
        />

        <System
          launchAtLogin={settings.launchAtStartup}
          restoreClipboard={settings.restoreClipboard}
          compute={settings.compute}
          activeCompute={activeCompute}
          onLaunchChange={(v) => onUpdate('launchAtStartup', v)}
          onRestoreChange={(v) => onUpdate('restoreClipboard', v)}
          onComputeChange={(v) => onUpdate('compute', v)}
        />
      </div>
    </div>
  )
}
