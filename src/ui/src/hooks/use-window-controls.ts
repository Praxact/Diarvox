import { useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { isTauri } from '@/lib/tauri'
import { useTauriSubscription } from './use-tauri-subscription'

export function useWindowControls() {
  const [isTauriEnv] = useState(() => isTauri())
  const [isMaximized, setIsMaximized] = useState(false)

  useTauriSubscription((isCancelled) => {
    if (!isTauriEnv) return Promise.resolve(undefined)
    const win = getCurrentWindow()
    const refreshMaximized = () => {
      void win
        .isMaximized()
        .then((maximized) => {
          if (!isCancelled()) setIsMaximized(maximized)
        })
        .catch(() => {
          // stays unmaximized on error; resize queries are best-effort
        })
    }
    refreshMaximized()
    return win.onResized(refreshMaximized)
  })

  const handleMinimize = () => {
    void getCurrentWindow()
      .minimize()
      .catch((error: unknown) => {
        console.error('failed to minimize window', error)
      })
  }

  const handleToggleMaximize = () => {
    void (async () => {
      try {
        const win = getCurrentWindow()
        await win.toggleMaximize()
        setIsMaximized(await win.isMaximized())
      } catch (error: unknown) {
        console.error('failed to toggle maximize', error)
      }
    })()
  }

  const handleClose = () => {
    void getCurrentWindow()
      .close()
      .catch((error: unknown) => {
        console.error('failed to close window', error)
      })
  }

  return { isTauriEnv, isMaximized, handleMinimize, handleToggleMaximize, handleClose }
}
