"use client"

import General from '@/components/general/General'
import Audio from '@/components/general/Audio'
import System from '@/components/general/System'
import type { DictationSettings } from '@/lib/tauri'

export default function GeneralPage({
  settings,
  onUpdate,
  micDevices,
}: {
  settings: DictationSettings
  onUpdate: <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => void
  micDevices: { id: string; label: string }[]
}) {
  return (
    <div className="min-h-svh bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        <General
          hotkey={settings.hotkey}
          onHotkeyChange={(hk) => onUpdate('hotkey', hk)}
          language={settings.language as 'en'}
          onLanguageChange={(l) => onUpdate('language', l)}
        />

        <Audio
          availableMicDevices={micDevices.length ? micDevices : [{ id: 'default', label: 'Default — System Default (WASAPI)' }]}
          micDeviceId={settings.micDeviceId ?? 'default'}
          onMicChange={(id) => onUpdate('micDeviceId', id === 'default' ? null as unknown as string : id)}
        />

        <System
          launchAtLogin={settings.launchAtStartup}
          restoreClipboard={settings.restoreClipboard}
          onLaunchChange={(v) => onUpdate('launchAtStartup', v)}
          onRestoreChange={(v) => onUpdate('restoreClipboard', v)}
        />
      </div>
    </div>
  )
}
