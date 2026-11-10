import { useEffect, useState } from "react"
import { diarizationModelStatus } from "@/lib/tauri"

/** True once the diarization weights exist on disk. Workspace tabs use it to
 * gate their per-item labels switches; the meeting page uses it to warn that
 * diarized labels need the model. Off/false by default (weights absent,
 * browser dev, or check failed). */
export function useLabelsReady(): boolean {
  const [ready, setReady] = useState(false)
  useEffect(() => {
    let cancelled = false
    void diarizationModelStatus()
      .then((value) => {
        if (!cancelled) setReady(value)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])
  return ready
}
