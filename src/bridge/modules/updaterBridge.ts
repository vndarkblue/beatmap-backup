import { commands } from '@/bindings/tauri'
import { getCachedAppInfo, unwrap } from '@/bridge/mappers'
import type {
  ElectronApi,
  UpdateCheckResult,
  UpdatePushEvent
} from '@/preload/electronApiTypes'

const DEFAULT_RELEASE_URL = 'https://github.com/vndarkblue/beatmap-backup/releases/latest'

export function createUpdaterBridge(): ElectronApi['updater'] {
  let lastCheckResult: UpdateCheckResult | null = null
  let isChecking = false
  const listeners = new Set<(event: UpdatePushEvent) => void>()

  const emitUpdateEvent = (evt: UpdatePushEvent): void => {
    for (const fn of listeners) fn(evt)
  }

  return {
    getAppVersion: async () => {
      const info = await getCachedAppInfo()
      return info.version
    },
    getDistributionType: async () => {
      const info = await getCachedAppInfo()
      return info.distributionType
    },
    getLastCheckResult: async () => lastCheckResult,
    getUpdateState: async () => ({
      isChecking,
      isDownloading: false,
      isDownloaded: false
    }),
    checkForUpdates: async (): Promise<UpdateCheckResult> => {
      isChecking = true
      emitUpdateEvent({ event: 'checking', data: null })
      const info = await getCachedAppInfo()
      try {
        const res = await unwrap(commands.checkForUpdates())
        const checkRes: UpdateCheckResult = {
          hasUpdate: res.updateAvailable,
          currentVersion: res.currentVersion,
          latestVersion: res.latestVersion ?? undefined,
          releaseNotes: res.releaseNotes ?? undefined,
          releaseDate: res.publishedAt ?? undefined,
          distributionType: info.distributionType,
          downloadUrl: res.releaseUrl ?? undefined
        }
        lastCheckResult = checkRes
        if (checkRes.hasUpdate) {
          emitUpdateEvent({ event: 'updateAvailable', data: checkRes })
        } else {
          emitUpdateEvent({
            event: 'updateNotAvailable',
            data: {
              currentVersion: checkRes.currentVersion,
              distributionType: checkRes.distributionType
            }
          })
        }
        return checkRes
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err)
        emitUpdateEvent({ event: 'error', data: { message: msg } })
        return {
          hasUpdate: false,
          currentVersion: info.version,
          distributionType: info.distributionType,
          error: msg
        }
      } finally {
        isChecking = false
      }
    },
    downloadUpdate: async () => {
      const url = lastCheckResult?.downloadUrl || DEFAULT_RELEASE_URL
      await unwrap(commands.openInShell({ target: { url } }))
      return { success: true }
    },
    installUpdate: () => {},
    openReleasePage: async () => {
      const url = lastCheckResult?.downloadUrl || DEFAULT_RELEASE_URL
      await unwrap(commands.openInShell({ target: { url } }))
    },
    downloadLinuxAppImage: async () => {
      const url = lastCheckResult?.downloadUrl || DEFAULT_RELEASE_URL
      await unwrap(commands.openInShell({ target: { url } }))
      return { success: true }
    },
    showInstallConfirm: async () => false,
    onEvent: (listener: (event: UpdatePushEvent) => void) => {
      listeners.add(listener)
      return () => {
        listeners.delete(listener)
      }
    }
  }
}
