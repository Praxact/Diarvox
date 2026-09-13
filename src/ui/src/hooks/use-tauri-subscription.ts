import { useEffect, useEffectEvent } from 'react'

type Unlisten = () => void

/**
 * Subscribes to a Tauri listener once on mount and tears it down on unmount.
 *
 * Guards the unmount-before-resolve race: when the subscription promise
 * resolves after unmount, its unlisten runs immediately instead of leaking.
 * Use the `isCancelled` probe to ignore late-arriving events in callbacks.
 */
export function useTauriSubscription(
  subscribe: (isCancelled: () => boolean) => Promise<Unlisten | undefined>,
) {
  const subscribeEvent = useEffectEvent(subscribe)
  useEffect(() => {
    let cancelled = false
    let unlisten: Unlisten | undefined
    const isCancelled = () => cancelled
    void subscribeEvent(isCancelled)
      .then((fn) => {
        if (cancelled) fn?.()
        else unlisten = fn
      })
      .catch(() => {})
    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [])
}
