import { useEffect, useState } from "react"
import {
  getSettings,
  isTauri,
  speakerLabelAvailability,
  type SpeakerLabelAvailability,
} from "@/lib/tauri"

const CHECKING: SpeakerLabelAvailability = {
  ready: false,
  reason: "Checking speaker-label availability…",
}

const BROWSER_UNAVAILABLE: SpeakerLabelAvailability = {
  ready: false,
  reason: "Speaker labels are available in the desktop app.",
}

/** Whether speaker labels are available for the active provider/model, plus
 * the reason when they are not. False/checking by default. */
export function useLabelsReady(): SpeakerLabelAvailability {
  const [availability, setAvailability] = useState<SpeakerLabelAvailability>(
    () => (isTauri() ? CHECKING : BROWSER_UNAVAILABLE),
  )
  useEffect(() => {
    if (!isTauri()) return
    let cancelled = false
    void getSettings()
      .then((settings) =>
        speakerLabelAvailability(settings.whisperProvider, settings.whisperModel),
      )
      .then((value) => {
        if (!cancelled) setAvailability(value)
      })
      .catch(() => {
        if (!cancelled) {
          setAvailability({
            ready: false,
            reason: "Couldn't check speaker-label availability.",
          })
        }
      })
    return () => {
      cancelled = true
    }
  }, [])
  return availability
}
