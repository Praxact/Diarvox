"use client"

// React import removed (new JSX transform)
import { useEffect, useState } from 'react'
import General from '@/components/general/Hotkey'
import Audio from '@/components/general/Audio'
import System from '@/components/general/System'
import { getHealth, recalibrateHost, type CalibrationInfo, type DictationSettings } from '@/lib/tauri'
import type { MicDevice } from '@/hooks/use-mic-devices'

export default function GeneralPage({
  settings,
  onUpdate,
  micDevices,
  isRefreshingMicDevices,
  onRefreshMicDevices,
}: {
  settings: DictationSettings
  onUpdate: <K extends keyof DictationSettings>(key: K, value: DictationSettings[K]) => void
  micDevices: MicDevice[]
  isRefreshingMicDevices: boolean
  onRefreshMicDevices: () => void
}) {
  // The self-test and the host calibration both run in the background at startup,
  // so these arrive late and can change on their own — poll rather than reading
  // once on mount.
  const [activeCompute, setActiveCompute] = useState<string | undefined>()
  const [calibration, setCalibration] = useState<CalibrationInfo | null>(null)
  const [hotkeyError, setHotkeyError] = useState<string | undefined>()
  const [isRecalibrating, setIsRecalibrating] = useState(false)
  const [recalibrateNotice, setRecalibrateNotice] = useState<string>()
  useEffect(() => {
    let cancelled = false
    const read = async () => {
      const health = await getHealth()
      if (cancelled) return
      setActiveCompute(health?.active_compute ?? undefined)
      setCalibration(health?.calibration ?? null)
      setHotkeyError(health?.hotkey_error ?? undefined)
    }
    void read()
    const timer = setInterval(read, 2000)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [settings.compute])

  // Re-measuring costs a transcription, so it runs on the daemon thread at the
  // next launch rather than blocking the UI thread.
  const handleRecalibrate = async () => {
    setIsRecalibrating(true)
    setRecalibrateNotice(undefined)
    try {
      await recalibrateHost()
      setCalibration(null)
      setRecalibrateNotice('Restart Diarvox to measure this machine again.')
    } catch (error) {
      setRecalibrateNotice(`Could not clear the measurement: ${String(error)}`)
      setIsRecalibrating(false)
    }
  }

  return (
    <div className="bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        <General
          hotkey={settings.hotkey}
          onHotkeyChange={(hk) => onUpdate('hotkey', hk)}
          hotkeyMode={settings.hotkeyMode}
          onHotkeyModeChange={(m) => onUpdate('hotkeyMode', m)}
          hotkeyError={hotkeyError}
        />

        <Audio
          availableMicDevices={micDevices}
          micDeviceId={settings.micDeviceId ?? 'default'}
          onMicChange={(id) => onUpdate('micDeviceId', id === 'default' ? null as unknown as string : id)}
          isRefreshingMicDevices={isRefreshingMicDevices}
          onRefreshMicDevices={onRefreshMicDevices}
          echoCancellation={settings.dictationEchoCancellation}
          onEchoCancellationChange={(v) => onUpdate('dictationEchoCancellation', v)}
        />

        <System
          launchAtLogin={settings.launchAtStartup}
          restoreClipboard={settings.restoreClipboard}
          compute={settings.compute}
          activeCompute={activeCompute}
          calibration={calibration}
          isRecalibrating={isRecalibrating}
          recalibrateNotice={recalibrateNotice}
          onRecalibrate={() => void handleRecalibrate()}
          onLaunchChange={(v) => onUpdate('launchAtStartup', v)}
          onRestoreChange={(v) => onUpdate('restoreClipboard', v)}
          onComputeChange={(v) => onUpdate('compute', v)}
        />
      </div>
    </div>
  )
}
