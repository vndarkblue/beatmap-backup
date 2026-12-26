import { describe, it, expect, vi, beforeEach } from 'vitest'
import { ref } from 'vue'
import type {
  LibraryStats_Serialize,
  UnifiedBackupRequest_Deserialize,
  UnifiedBackupResult
} from '../../src/bindings/tauri'
import type { ExportEstimateResult } from '../../src/preload/electronApiTypes'
import type { CollectionItem } from '../../src/composables/useBackupWorkflow'

const mockInvoke = vi.fn()
const mockEmit = vi.fn()
const mockListen = vi.fn().mockResolvedValue(() => {})

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => mockInvoke(...args)
}))

vi.mock('@tauri-apps/api/event', () => ({
  emit: (...args: unknown[]) => mockEmit(...args),
  listen: (...args: unknown[]) => mockListen(...args),
  once: vi.fn().mockResolvedValue(() => {}),
  emitTo: vi.fn()
}))

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    minimize: vi.fn(),
    toggleMaximize: vi.fn(),
    close: vi.fn(),
    isMaximized: vi.fn().mockResolvedValue(false),
    onResized: vi.fn().mockResolvedValue(() => {})
  })
}))

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key
  })
}))

import { initTauriBridge } from '../../src/bridge/tauriBridge'
import { useUnifiedBackup } from '../../src/composables/useUnifiedBackup'

describe('Spec 001 — Unified Backup IPC Contract & Warnings Surface (Group D: TC-17)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    Object.defineProperty(globalThis, 'window', {
      value: globalThis,
      writable: true,
      configurable: true
    })
    initTauriBridge()
  })

  // TC-17 (`FR-01`, `FR-05`, `FR-06`):
  // - All 4 frontend export entry points (`useUnifiedBackup`, `backupBridge.export`,
  //   `databaseBridge.exportFilteredBackup`, `downloadBridge.exportFailedBackup`) route exclusively
  //   through `run_unified_backup` with 0 calls to legacy commands (`export_bbak`, `export_local_osz`, `export_multi_backup`).
  // - Manifest-only exports always prompt `select_save_backup_file` (`mode: 'singleManifestFile'`);
  //   binary exports always prompt `select_directory` (`mode: 'directoryBundle'`).
  // - `databaseBridge.getStatus()` propagates real `isDirty` and `lastSyncedMtimeMs`.
  // - `useUnifiedBackup` surfaces non-empty `warnings` returned by `run_unified_backup`.
  it('tc17_frontend_routes_all_exports_through_run_unified_backup_and_surfaces_warnings', async () => {
    const unifiedCalls: UnifiedBackupRequest_Deserialize[] = []

    const mockBundleResult: UnifiedBackupResult = {
      summary: {
        totalBeatmapsets: 12,
        totalBeatmaps: 48,
        totalCollections: 2,
        totalSkins: 1,
        totalScores: 5,
        totalReplays: 3,
        totalArchiveBytes: 25_000_000,
        outputPath: 'D:/Backups/osu!backup_2026-12-19_15-00-00'
      },
      warnings: [
        {
          kind: 'skin',
          source: 'stable',
          displayName: 'MissingYugenSkin',
          reason: 'Skin directory not found on disk'
        }
      ],
      autoSyncedSources: ['stable']
    }

    const mockManifestResult: UnifiedBackupResult = {
      summary: {
        totalBeatmapsets: 3,
        totalBeatmaps: 9,
        totalCollections: 1,
        totalSkins: 0,
        totalScores: 0,
        totalReplays: 0,
        totalArchiveBytes: 0,
        outputPath: 'D:/Backups/selected.bbak'
      },
      warnings: [],
      autoSyncedSources: []
    }

    mockInvoke.mockImplementation((cmd: string, payload?: Record<string, unknown>) => {
      if (cmd === 'get_settings') {
        return Promise.resolve({
          theme: 'dark',
          locale: 'vi',
          osuStableDir: 'D:/osu!',
          osuLazerDir: 'D:/osu-lazer',
          downloadDirectory: 'D:/Downloads',
          mirrors: [],
          autoImportToOsu: false,
          noVideoDefault: false,
          maxParallelDownloads: 3,
          waitForDownloadsOnPause: true,
          removeFromStable: false,
          removeFromLazer: false,
          skinConflictPolicy: 'skip',
          smartScoreMerge: true,
          collectionMergeMode: 'union',
          checkUpdates: true,
          hasBeatconnectToken: false
        })
      }

      if (cmd === 'get_library_stats') {
        const stats: LibraryStats_Serialize = {
          totalBeatmapsets: 100,
          totalBeatmaps: 400,
          totalCollections: 4,
          totalSkins: 2,
          totalScores: 10,
          totalReplays: 5,
          databaseSizeBytes: 102400,
          lastSyncTime: '2026-12-19T08:00:00Z',
          modesBreakdown: {
            total: 400,
            ranked: 350,
            approved: 10,
            qualified: 0,
            loved: 20,
            pending: 5,
            graveyard: 10,
            unranked: 5,
            osu: 300,
            taiko: 30,
            catch: 20,
            mania: 50
          },
          sourceBreakdown: { osuDb: 350, lazerDb: 50, localScan: 0 },
          stableSource: {
            configured: true,
            fileExists: true,
            filePath: 'D:/osu!/osu!.db',
            fileSizeBytes: 9000,
            fileMtimeMs: 2_000_000,
            lastSyncedMtimeMs: 1_500_000,
            lastSyncedSizeBytes: 8500,
            isDirty: true,
            beatmapsetCount: 80,
            beatmapCount: 350,
            skinCount: 2,
            scoreCount: 10,
            replayCount: 5,
            collectionCount: 3,
            lastSyncTime: '2026-12-18T08:00:00Z'
          },
          lazerSource: {
            configured: true,
            fileExists: true,
            filePath: 'D:/osu-lazer/client.realm',
            fileSizeBytes: 4000,
            fileMtimeMs: 1_800_000,
            lastSyncedMtimeMs: 1_800_000,
            lastSyncedSizeBytes: 4000,
            isDirty: false,
            beatmapsetCount: 20,
            beatmapCount: 50,
            skinCount: 0,
            scoreCount: 0,
            replayCount: 0,
            collectionCount: 1,
            lastSyncTime: '2026-12-19T08:00:00Z'
          }
        }
        return Promise.resolve(stats)
      }

      if (cmd === 'select_save_backup_file') {
        return Promise.resolve('D:/Backups/selected.bbak')
      }

      if (cmd === 'select_directory') {
        return Promise.resolve('D:/Backups')
      }

      if (cmd === 'get_filtered_beatmapset_ids') {
        return Promise.resolve([101, 202])
      }

      if (cmd === 'filter_beatmapsets') {
        return Promise.resolve({
          items: [{ id: 101 }, { id: 202 }],
          total: 2,
          totalBeatmaps: 6,
          offset: 0,
          limit: 50000,
          hasMore: false
        })
      }

      if (cmd === 'get_download_queue') {
        return Promise.resolve([
          {
            beatmapsetId: 909,
            title: 'Failed Song',
            artist: 'Artist',
            creator: 'Mapper',
            status: 'failed',
            progress: 0,
            bytesDownloaded: 0,
            totalBytes: 0,
            speedBytesPerSec: 0,
            currentMirror: 'catboy',
            retries: 3,
            errorMessage: '404',
            queuedAt: 1700000000,
            fileName: null,
            filePath: null,
            lastUsedMirror: null
          }
        ])
      }

      if (cmd === 'run_unified_backup') {
        const req = payload?.request as UnifiedBackupRequest_Deserialize
        unifiedCalls.push(req)
        if (req.target.mode === 'directoryBundle') {
          return Promise.resolve(mockBundleResult)
        }
        return Promise.resolve(mockManifestResult)
      }

      return Promise.reject(new Error(`Unexpected legacy or unhandled IPC command: ${cmd}`))
    })

    // 1. `database.getStatus()` propagates real `isDirty` and `lastSyncedMtimeMs`
    const dbStatus = await window.electronAPI.database.getStatus()
    expect(dbStatus.stable.isDirty).toBe(true)
    expect(dbStatus.stable.lastFileMtime).toBe(1_500_000)
    expect(dbStatus.stable.currentFileMtime).toBe(2_000_000)
    expect(dbStatus.lazer.isDirty).toBe(false)

    // 2. `backup.export` without binary assets -> Save File dialog + `singleManifestFile`
    const liteExport = await window.electronAPI.backup.export({
      stable: true,
      lazer: false,
      backupOnlineIds: true,
      backupLocalBeatmaps: false,
      backupByCollection: true,
      selectedCollections: ['stable:Favorites']
    })
    expect(liteExport.success).toBe(true)
    expect(unifiedCalls.at(-1)?.target).toEqual({
      mode: 'singleManifestFile',
      filePath: 'D:/Backups/selected.bbak'
    })

    // 3. `backup.export` with binary assets (`backupLocalBeatmaps: true`) -> Select Directory + `directoryBundle`
    const bundleExport = await window.electronAPI.backup.export({
      stable: true,
      lazer: true,
      backupOnlineIds: true,
      backupLocalBeatmaps: true,
      backupByCollection: false
    })
    expect(bundleExport.success).toBe(true)
    expect(unifiedCalls.at(-1)?.target).toEqual({
      mode: 'directoryBundle',
      parentDirectory: 'D:/Backups'
    })

    // 4. `database.exportFilteredBackup` -> prompts `select_save_backup_file` + `singleManifestFile`
    const filteredRes = await window.electronAPI.database.exportFilteredBackup({
      generalSearch: 'xi'
    })
    expect(filteredRes.success).toBe(true)
    expect(unifiedCalls.at(-1)?.target).toEqual({
      mode: 'singleManifestFile',
      filePath: 'D:/Backups/selected.bbak'
    })
    expect(unifiedCalls.at(-1)?.selectedSetIds).toEqual([101, 202])

    // 5. `download.exportFailedBackup` -> prompts `select_save_backup_file` + `singleManifestFile`
    const failedRes = await window.electronAPI.download.exportFailedBackup()
    expect(failedRes.success).toBe(true)
    expect(unifiedCalls.at(-1)?.target).toEqual({
      mode: 'singleManifestFile',
      filePath: 'D:/Backups/selected.bbak'
    })
    expect(unifiedCalls.at(-1)?.selectedSetIds).toEqual([909])

    // 6. `useUnifiedBackup` bundle export surfaces `warnings` from `UnifiedBackupResult`
    const unified = useUnifiedBackup({
      stableBackup: ref(true),
      lazerBackup: ref(false),
      backupOnlineIds: ref(true),
      backupLocalBeatmaps: ref(true),
      mergeCollectionNames: ref(true),
      collections: ref<CollectionItem[]>([]),
      selectedCollectionKeys: ref<string[]>([]),
      isEstimating: ref(false),
      estimatePayload: ref<ExportEstimateResult | null>(null)
    })

    await unified.handleUnifiedExport()
    expect(unified.lastExportedDir.value).toBe('D:/Backups/osu!backup_2026-12-19_15-00-00')
    expect(unified.unifiedWarnings.value).toHaveLength(1)
    expect(unified.unifiedWarnings.value[0]?.displayName).toBe('MissingYugenSkin')

    // 7. Zero invocations of removed legacy commands
    const invokedCommandNames = mockInvoke.mock.calls.map((c) => c[0])
    expect(invokedCommandNames).not.toContain('export_bbak')
    expect(invokedCommandNames).not.toContain('export_local_osz')
    expect(invokedCommandNames).not.toContain('export_multi_backup')
  })
})
