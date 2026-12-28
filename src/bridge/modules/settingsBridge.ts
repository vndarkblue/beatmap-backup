import { commands } from '@/bindings/tauri'
import type { MirrorId, SettingsPatch_Deserialize } from '@/bindings/tauri'
import { joinPath, mapMirrorIdToName, mapMirrorNameToId, unwrap } from '@/bridge/mappers'
import type {
  AppSettings,
  ElectronApi,
  PathValidationResult,
  StartupAutoDetectResult
} from '@/preload/electronApiTypes'

export function createSettingsBridge(): ElectronApi['settings'] {
  return {
    get: async (): Promise<AppSettings> => {
      const s = await unwrap(commands.getSettings())
      return {
        osuStablePath: s.osuStableDir || '',
        osuStableSongsPath: s.osuStableDir ? joinPath(s.osuStableDir, 'Songs') : '',
        osuLazerPath: s.osuLazerDir || '',
        osuLazerResolvedDataPath: s.osuLazerDir ? joinPath(s.osuLazerDir, 'files') : '',
        autoDetectWarningDismissed: false,
        downloadThreadCount: s.maxParallelDownloads,
        selectedMirrors: (s.mirrors ?? [])
          .filter((m) => m.enabled)
          .map((m) => mapMirrorIdToName(m.id) || m.id),
        waitForDownloadsOnPause: s.waitForDownloadsOnPause,
        downloadPath: s.downloadDirectory || '',
        hasBeatconnectToken: s.hasBeatconnectApiKey,
        noVideo: s.noVideoDefault,
        removeFromStable: s.removeFromStable,
        removeFromLazer: s.removeFromLazer,
        skinConflictPolicy: s.skinConflictPolicy,
        smartScoreMerge: s.smartScoreMerge,
        collectionMergeMode: s.collectionMergeMode,
        theme: s.theme,
        locale: s.locale
      }
    },
    update: async (patch: Partial<AppSettings>): Promise<{ success: boolean }> => {
      const rustPatch: SettingsPatch_Deserialize = {}
      if (patch.osuStablePath !== undefined) {
        rustPatch.osuStableDir = patch.osuStablePath || null
      }
      if (patch.osuLazerPath !== undefined) {
        rustPatch.osuLazerDir = patch.osuLazerPath || null
      }
      if (patch.downloadPath !== undefined) {
        rustPatch.downloadDirectory = patch.downloadPath || null
      }
      if (patch.downloadThreadCount !== undefined) {
        rustPatch.maxParallelDownloads = patch.downloadThreadCount
      }
      if (patch.waitForDownloadsOnPause !== undefined) {
        rustPatch.waitForDownloadsOnPause = patch.waitForDownloadsOnPause
      }
      if (patch.noVideo !== undefined) {
        rustPatch.noVideoDefault = patch.noVideo
      }
      if (patch.removeFromStable !== undefined) {
        rustPatch.removeFromStable = patch.removeFromStable
      }
      if (patch.removeFromLazer !== undefined) {
        rustPatch.removeFromLazer = patch.removeFromLazer
      }
      if (patch.skinConflictPolicy !== undefined) {
        rustPatch.skinConflictPolicy = patch.skinConflictPolicy
      }
      if (patch.smartScoreMerge !== undefined) {
        rustPatch.smartScoreMerge = patch.smartScoreMerge
      }
      if (patch.collectionMergeMode !== undefined) {
        rustPatch.collectionMergeMode = patch.collectionMergeMode
      }
      if (patch.selectedMirrors !== undefined) {
        const allMirrorIds: MirrorId[] = [
          'osu-direct',
          'nerinyan',
          'catboy',
          'nekoha',
          'beatconnect',
          'sayobot'
        ]
        const selectedIds = patch.selectedMirrors
          .map(mapMirrorNameToId)
          .filter((m): m is MirrorId => m !== null)
        const selectedSet = new Set(selectedIds)
        rustPatch.mirrors = [
          ...selectedIds.map((id, idx) => ({ id, enabled: true, priority: idx + 1 })),
          ...allMirrorIds
            .filter((id) => !selectedSet.has(id))
            .map((id, idx) => ({
              id,
              enabled: false,
              priority: selectedIds.length + idx + 1
            }))
        ]
      }
      if (patch.theme !== undefined) {
        rustPatch.theme = patch.theme
      }
      if (patch.locale !== undefined) {
        rustPatch.locale = patch.locale
      }
      await unwrap(commands.updateSettings(rustPatch))
      return { success: true }
    },
    reset: async (): Promise<{ success: boolean }> => {
      await unwrap(commands.resetSettings())
      return { success: true }
    },
    validatePath: async (
      target: 'stable' | 'lazer' | 'download',
      customPath?: string
    ): Promise<PathValidationResult> => {
      const res = await unwrap(commands.validateOsuPath(target, customPath || ''))
      return {
        valid: res.valid,
        error: res.error ?? null
      }
    },
    getAutoDetectStatus: async (): Promise<StartupAutoDetectResult> => {
      const detected = await unwrap(commands.detectOsuPaths())
      return {
        didUpdateStablePath: !!detected.stableDir,
        didUpdateLazerPath: !!detected.lazerDir,
        showWarning: false
      }
    },
    hasBeatconnectToken: async (): Promise<boolean> => {
      const s = await unwrap(commands.getSettings())
      return s.hasBeatconnectApiKey
    },
    setBeatconnectToken: async (token: string): Promise<{ success: boolean }> => {
      await unwrap(commands.setBeatconnectToken(token.trim() ? token.trim() : null))
      return { success: true }
    }
  }
}
