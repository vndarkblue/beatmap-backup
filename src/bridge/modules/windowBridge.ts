import { getCurrentWindow } from '@tauri-apps/api/window'
import type { ElectronApi } from '@/preload/electronApiTypes'

export function createWindowBridge(): ElectronApi['windowControls'] {
  return {
    minimize: () => {
      getCurrentWindow()
        .minimize()
        .catch((e) => {
          console.warn('Window minimize failed:', e)
        })
    },
    maximize: () => {
      getCurrentWindow()
        .toggleMaximize()
        .catch((e) => {
          console.warn('Window toggle maximize failed:', e)
        })
    },
    close: () => {
      getCurrentWindow()
        .close()
        .catch((e) => {
          console.warn('Window close failed:', e)
        })
    },
    isMaximized: async (): Promise<boolean> => {
      try {
        return await getCurrentWindow().isMaximized()
      } catch {
        return false
      }
    },
    onMaximizeChange: (listener: (isMaximized: boolean) => void) => {
      let unlisten: (() => void) | null = null
      let active = true
      getCurrentWindow()
        .onResized(async () => {
          if (!active) return
          try {
            const max = await getCurrentWindow().isMaximized()
            listener(max)
          } catch {
            // ignore
          }
        })
        .then((fn) => {
          if (!active) fn()
          else unlisten = fn
        })
        .catch(() => {})

      return () => {
        active = false
        unlisten?.()
      }
    }
  }
}
