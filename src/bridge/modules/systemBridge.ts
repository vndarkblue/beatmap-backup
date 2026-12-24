import { commands } from '@/bindings/tauri'
import { getCachedAppInfo, unwrap } from '@/bridge/mappers'
import type { ElectronApi, MirrorStatus } from '@/preload/electronApiTypes'

export function createSystemBridge(): ElectronApi['system'] {
  return {
    selectDirectory: async (): Promise<string> => {
      const res = await unwrap(commands.selectDirectory(null))
      return res || ''
    },
    selectBackupFile: async (): Promise<string> => {
      const res = await unwrap(commands.selectBackupFile())
      return res || ''
    },
    openPath: async (targetPath: string): Promise<string> => {
      try {
        await unwrap(commands.openInShell({ target: { folder: targetPath } }))
        return ''
      } catch (err) {
        return err instanceof Error ? err.message : String(err)
      }
    },
    openExternal: async (url: string): Promise<void> => {
      await unwrap(commands.openInShell({ target: { url } }))
    },
    showItemInFolder: async (targetPath: string): Promise<boolean> => {
      await unwrap(commands.openInShell({ target: { item: targetPath } }))
      return true
    },
    getMirrorsStatus: async (): Promise<MirrorStatus[]> => {
      const statuses = await unwrap(commands.checkMirrorsStatus())
      return statuses.map((s) => ({
        name: s.name,
        isOnline: s.isOnline,
        lastChecked: s.lastChecked,
        responseTimeMs: s.responseTimeMs ?? null,
        error: s.error ?? undefined,
        isWarpBlocked: s.isWarpBlocked
      }))
    },
    openLogFolder: async (): Promise<string> => {
      const info = await getCachedAppInfo()
      await unwrap(commands.openInShell({ target: { folder: info.logsDir } }))
      return info.logsDir
    },
    getDiagnosticInfo: async (): Promise<string> => {
      return await unwrap(commands.getDiagnosticInfo())
    },
    reportRendererError: (payload) => {
      console.error('[Renderer Error]', payload)
      void commands.reportRendererError({
        message: payload.message,
        stack: payload.stack ?? null,
        component: payload.component ?? null
      })
    }
  }
}
