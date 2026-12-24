import { commands, events } from '@/bindings/tauri'
import type { ClientSourceType, UnifiedBackupRequest_Deserialize } from '@/bindings/tauri'
import { subscribeTauriEvent, unwrap } from '@/bridge/mappers'
import type { ElectronApi, MultiBackupProgress } from '@/preload/electronApiTypes'

export function createMultiBackupBridge(): ElectronApi['multiBackup'] {
  return {
    getCachedSkins: async () => {
      return await unwrap(commands.getCachedSkins())
    },
    scanSkins: async (clientType: ClientSourceType, clientPath: string) => {
      return await unwrap(commands.scanSkins(clientType, clientPath))
    },
    scanScores: async (clientType: ClientSourceType, clientPath: string) => {
      return await unwrap(commands.scanScores(clientType, clientPath))
    },
    runUnified: async (request: UnifiedBackupRequest_Deserialize) => {
      return await unwrap(commands.runUnifiedBackup(request))
    },
    cancelExport: async () => {
      await commands.cancelMultiBackup()
    },
    onProgress: (listener: (progress: MultiBackupProgress) => void) =>
      subscribeTauriEvent(events.multiBackupProgressEvent, listener)
  }
}
