"use client"

import General from '@/components/general/hotkey'
import Audio from '@/components/general/audio'
import System from '@/components/general/system'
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
          onLaunchChange={(v) => onUpdate('launchAtStartup', v)}
          onRestoreChange={(v) => onUpdate('restoreClipboard', v)}
        />
      </div>
    </div>
  )
}
