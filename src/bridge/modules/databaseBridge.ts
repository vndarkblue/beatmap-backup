import { commands, events } from '@/bindings/tauri'
import {
  buildBeatmapFilterQuery,
  getBackupTimestamp,
  joinPath,
  subscribeTauriEvent,
  unwrap
} from '@/bridge/mappers'
import type { ElectronApi, ManualSyncResult } from '@/preload/electronApiTypes'

export function createDatabaseBridge(): ElectronApi['database'] {
  return {
    getStatus: async () => {
      const stats = await unwrap(commands.getLibraryStats())
      const settings = await unwrap(commands.getSettings())
      return {
        schemaVersion: 5,
        totals: {
          beatmapsets: stats.totalBeatmapsets,
          beatmaps: stats.totalBeatmaps,
          collections: stats.totalCollections,
          skins: stats.totalSkins,
          scores: stats.totalScores,
          replays: stats.totalReplays,
          databaseSizeBytes: stats.databaseSizeBytes
        },
        modesBreakdown: stats.modesBreakdown,
        sourceBreakdown: stats.sourceBreakdown,
        stable: {
          configured: stats.stableSource?.configured ?? !!settings.osuStableDir,
          fileExists: stats.stableSource?.fileExists ?? !!settings.osuStableDir,
          filePath: stats.stableSource?.filePath ?? null,
          fileSizeBytes: stats.stableSource?.fileSizeBytes ?? null,
          lastSyncAt: stats.stableSource?.lastSyncTime
            ? Date.parse(stats.stableSource.lastSyncTime)
            : stats.lastSyncTime
              ? Date.parse(stats.lastSyncTime)
              : null,
          lastFileMtime: stats.stableSource?.lastSyncedMtimeMs ?? null,
          currentFileMtime: stats.stableSource?.fileMtimeMs ?? null,
          beatmapsetCount: stats.stableSource?.beatmapsetCount ?? 0,
          beatmapCount: stats.stableSource?.beatmapCount ?? stats.sourceBreakdown?.osuDb ?? 0,
          skinCount: stats.stableSource?.skinCount ?? 0,
          scoreCount: stats.stableSource?.scoreCount ?? 0,
          replayCount: stats.stableSource?.replayCount ?? 0,
          collectionCount: stats.stableSource?.collectionCount ?? 0,
          isDirty: stats.stableSource?.isDirty ?? false
        },
        lazer: {
          configured: stats.lazerSource?.configured ?? !!settings.osuLazerDir,
          fileExists: stats.lazerSource?.fileExists ?? !!settings.osuLazerDir,
          filePath: stats.lazerSource?.filePath ?? null,
          fileSizeBytes: stats.lazerSource?.fileSizeBytes ?? null,
          lastSyncAt: stats.lazerSource?.lastSyncTime
            ? Date.parse(stats.lazerSource.lastSyncTime)
            : stats.lastSyncTime
              ? Date.parse(stats.lastSyncTime)
              : null,
          lastFileMtime: stats.lazerSource?.lastSyncedMtimeMs ?? null,
          currentFileMtime: stats.lazerSource?.fileMtimeMs ?? null,
          beatmapsetCount: stats.lazerSource?.beatmapsetCount ?? 0,
          beatmapCount: stats.lazerSource?.beatmapCount ?? stats.sourceBreakdown?.lazerDb ?? 0,
          skinCount: stats.lazerSource?.skinCount ?? 0,
          scoreCount: stats.lazerSource?.scoreCount ?? 0,
          replayCount: stats.lazerSource?.replayCount ?? 0,
          collectionCount: stats.lazerSource?.collectionCount ?? 0,
          isDirty: stats.lazerSource?.isDirty ?? false
        }
      }
    },
    sync: async (options?: { source?: 'stable' | 'lazer' | 'all'; force?: boolean }) => {
      const settings = await unwrap(commands.getSettings())
      const src = options?.source || 'all'
      if ((src === 'stable' || src === 'all') && settings.osuStableDir) {
        await unwrap(commands.syncOsuDb(settings.osuStableDir))
      }
      if ((src === 'lazer' || src === 'all') && settings.osuLazerDir) {
        await unwrap(commands.syncLazerDb(settings.osuLazerDir))
      }
      return { success: true }
    },
    scanLocalSongs: async (songsDir?: string) => {
      let dir = songsDir
      if (!dir) {
        const settings = await unwrap(commands.getSettings())
        if (settings.osuStableDir) {
          dir = joinPath(settings.osuStableDir, 'Songs')
        }
      }
      if (!dir) {
        throw new Error('No Songs directory configured')
      }
      await unwrap(commands.scanLocalSongs(dir))
      return { success: true }
    },
    clearDatabase: async () => {
      await unwrap(commands.clearDatabase())
      return { success: true }
    },
    syncCollections: async (): Promise<ManualSyncResult> => {
      try {
        const res = await unwrap(commands.syncMissingCollectionMaps())
        if (res.rateLimited) {
          return {
            success: false,
            executed: false,
            reason: 'cooldown',
            retryAfterMs: res.retryAfterMs ?? 60_000
          }
        }
        return {
          success: true,
          executed: true,
          status: {
            pending: Math.max(
              0,
              res.missingLocalCount - res.resolvedCount - res.notFoundCount
            ),
            resolved: res.resolvedCount,
            notFound: res.notFoundCount,
            failed: res.failedCount,
            missingLocal: res.missingLocalCount,
            lastRunAt: Date.now(),
            running: false
          }
        }
      } catch (err) {
        return {
          success: false,
          executed: false,
          error: err instanceof Error ? err.message : String(err)
        }
      }
    },
    filterBeatmaps: async (filter: Record<string, unknown>) => {
      const query = buildBeatmapFilterQuery(filter)
      const startTime = performance.now()
      const res = await unwrap(commands.filterBeatmaps(query))
      const durationMs = Math.round(performance.now() - startTime)

      const rows = res.items.map((bm) => ({
        md5: bm.md5,
        beatmapId: bm.beatmapId,
        beatmapsetId: bm.beatmapsetId,
        artist: bm.artist,
        artistUnicode: bm.artistUnicode,
        title: bm.title,
        titleUnicode: bm.titleUnicode,
        creator: bm.creator,
        version: bm.version,
        modeInt:
          bm.mode === 'osu'
            ? 0
            : bm.mode === 'taiko'
              ? 1
              : bm.mode === 'catch' || bm.mode === 'fruits'
                ? 2
                : 3,
        stars: bm.stars,
        bpm: bm.bpm,
        cs: bm.cs,
        ar: bm.ar,
        hp: bm.hp,
        od: bm.od,
        lengthSec: bm.totalLength,
        status: bm.status
      }))

      const page = (filter.page as number) || 1
      const pageSize = (filter.pageSize as number) || 25

      return {
        beatmapCount: res.totalBeatmaps,
        beatmapsetCount: res.totalBeatmapsets,
        durationMs,
        page,
        pageSize,
        rows
      }
    },
    exportFilteredBackup: async (filter: Record<string, unknown>) => {
      const query = buildBeatmapFilterQuery(filter)
      const setIds = await unwrap(commands.getFilteredBeatmapsetIds(query))

      if (setIds.length === 0) {
        return {
          success: false,
          count: 0,
          error: 'No beatmaps found to export'
        }
      }

      const defaultFileName = `osu!backup_filtered_${getBackupTimestamp()}.bbak`
      const savePath = await unwrap(commands.selectSaveBackupFile(defaultFileName)).catch(
        () => null
      )
      if (!savePath) {
        return {
          success: false,
          count: 0,
          error: 'cancelled'
        }
      }

      const rawSources = Array.isArray(filter.dataSources) ? (filter.dataSources as string[]) : []
      const hasStable = rawSources.includes('osu_db') || rawSources.includes('local_scan')
      const hasLazer = rawSources.includes('lazer_db')
      let sourceClient: 'stable' | 'lazer' | 'hybrid' = 'hybrid'
      if (hasStable && !hasLazer) {
        sourceClient = 'stable'
      } else if (hasLazer && !hasStable) {
        sourceClient = 'lazer'
      }

      const exportRes = await unwrap(
        commands.runUnifiedBackup({
          target: {
            mode: 'singleManifestFile',
            filePath: savePath
          },
          sourceClient,
          includeBeatmaps: true,
          backupOnlineIds: true,
          backupLocalBeatmaps: false,
          packageAllBeatmaps: false,
          backupSelectedMapReplays: false,
          includeOrphanedAndExportedReplays: false,
          selectedSetIds: setIds,
          selectedSkinIds: null,
          includeCollections: false,
          mergeCollectionNames: false,
          selectedCollectionKeys: null
        })
      )

      return {
        success: true,
        count: exportRes.summary.totalBeatmapsets,
        filePath: exportRes.summary.outputPath,
        warnings: exportRes.warnings
      }
    },
    onSyncProgress: (listener) =>
      subscribeTauriEvent(events.syncProgressEvent, (p) => {
        listener({
          source: 'stable',
          phase: 'progress',
          message: p.stage,
          processed: p.current,
          total: p.total
        })
      })
  }
}
