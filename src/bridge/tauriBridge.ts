import { createBackupBridge } from '@/bridge/modules/backupBridge'
import { createDatabaseBridge } from '@/bridge/modules/databaseBridge'
import { createDownloadBridge } from '@/bridge/modules/downloadBridge'
import { createMultiBackupBridge } from '@/bridge/modules/multiBackupBridge'
import { createRestoreBridge } from '@/bridge/modules/restoreBridge'
import { createSettingsBridge } from '@/bridge/modules/settingsBridge'
import { createSystemBridge } from '@/bridge/modules/systemBridge'
import { createUpdaterBridge } from '@/bridge/modules/updaterBridge'
import { createWindowBridge } from '@/bridge/modules/windowBridge'
import type { ElectronApi } from '@/preload/electronApiTypes'

export {
  mapMirrorIdToName,
  mapMirrorNameToId,
  mapQueueItemToTask
} from '@/bridge/mappers'

export function initTauriBridge(): void {
  if (typeof window === 'undefined') return

  const electronApi: ElectronApi = {
    settings: createSettingsBridge(),
    download: createDownloadBridge(),
    database: createDatabaseBridge(),
    backup: createBackupBridge(),
    multiBackup: createMultiBackupBridge(),
    restore: createRestoreBridge(),
    system: createSystemBridge(),
    updater: createUpdaterBridge(),
    windowControls: createWindowBridge()
  }

  window.electronAPI = electronApi
}
