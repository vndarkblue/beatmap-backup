import { commands, events } from '@/bindings/tauri'
import type { ClientSourceType, CollectionSource } from '@/bindings/tauri'
import { getBackupTimestamp, subscribeTauriEvent, unwrap } from '@/bridge/mappers'
import type {
  CollectionPreviewItem,
  CollectionPreviewResult,
  ElectronApi,
  ExportDataOptions,
  ExportDataResult,
  ExportEstimateResult,
  LocalExportProgress,
  PreviewCollectionOptions
} from '@/preload/electronApiTypes'

export function createBackupBridge(): ElectronApi['backup'] {
  return {
    previewCollections: async (
      options: PreviewCollectionOptions
    ): Promise<CollectionPreviewResult> => {
      const rawCollections: CollectionPreviewItem[] = []
      const errors: { stable?: string; lazer?: string } = {}
      if (options.stable) {
        try {
          const list = await unwrap(commands.getCollections('stable' as CollectionSource))
          for (const c of list) {
            rawCollections.push({
              key: `stable:${c.name}`,
              name: c.name,
              source: 'stable',
              mapCount: c.beatmapCount,
              resolvedCount: Math.max(0, c.beatmapCount - c.missingCount),
              pendingCount: 0,
              apiNotFoundCount: 0,
              missingLocalCount: c.missingCount
            })
          }
        } catch (e) {
          errors.stable = e instanceof Error ? e.message : String(e)
          console.warn('Failed to read stable collections:', e)
        }
      }
      if (options.lazer) {
        try {
          const list = await unwrap(commands.getCollections('lazer' as CollectionSource))
          for (const c of list) {
            rawCollections.push({
              key: `lazer:${c.name}`,
              name: c.name,
              source: 'lazer',
              mapCount: c.beatmapCount,
              resolvedCount: Math.max(0, c.beatmapCount - c.missingCount),
              pendingCount: 0,
              apiNotFoundCount: 0,
              missingLocalCount: c.missingCount
            })
          }
        } catch (e) {
          errors.lazer = e instanceof Error ? e.message : String(e)
          console.warn('Failed to read lazer collections:', e)
        }
      }

      let collections: CollectionPreviewItem[] = rawCollections
      if (options.mergeMode === 'merge' && options.stable && options.lazer) {
        const mergedMap = new Map<string, CollectionPreviewItem>()
        for (const item of rawCollections) {
          const existing = mergedMap.get(item.name)
          if (!existing) {
            mergedMap.set(item.name, { ...item })
          } else {
            existing.key = `both:${item.name}`
            existing.source = 'both'
            existing.mapCount += item.mapCount
            existing.resolvedCount += item.resolvedCount
            existing.pendingCount += item.pendingCount
            existing.apiNotFoundCount += item.apiNotFoundCount
            existing.missingLocalCount += item.missingLocalCount
          }
        }
        collections = Array.from(mergedMap.values())
      }

      return {
        success: true,
        collections,
        errors: Object.keys(errors).length > 0 ? errors : undefined,
        syncStatus: {
          pending: 0,
          resolved: collections.reduce((acc, c) => acc + c.resolvedCount, 0),
          notFound: 0,
          failed: 0,
          missingLocal: collections.reduce((acc, c) => acc + c.missingLocalCount, 0),
          lastRunAt: Date.now(),
          running: false
        }
      }
    },
    estimate: async (options: ExportDataOptions): Promise<ExportEstimateResult> => {
      const res = await unwrap(
        commands.estimateBackup({
          stable: options.stable,
          lazer: options.lazer,
          backupOnlineIds: !!options.backupOnlineIds,
          backupLocalBeatmaps: !!options.backupLocalBeatmaps,
          packageAllBeatmaps: !!options.packageAllBeatmaps,
          selectedSetIds: options.selectedSetIds ?? null,
          backupByCollection: !!options.backupByCollection,
          selectedCollections: options.selectedCollections ?? null
        })
      )
      return {
        count: res.count,
        estimatedBytes: res.estimatedBytes,
        localCount: res.localCount,
        onlineBytes: res.onlineBytes ?? undefined,
        localBytes: res.localBytes ?? undefined
      }
    },
    export: async (options: ExportDataOptions): Promise<ExportDataResult> => {
      if (!options.backupOnlineIds && !options.backupLocalBeatmaps) {
        return {
          success: false,
          count: 0,
          outputPath: '',
          error: 'No export option selected'
        }
      }

      const selectedCollections =
        options.backupByCollection && options.selectedCollections
          ? options.selectedCollections
          : null
      const mergeCollectionNames = options.collectionMergeMode !== 'split'
      const sourceClient: ClientSourceType =
        options.stable && options.lazer
          ? 'hybrid'
          : options.lazer
            ? 'lazer'
            : 'stable'

      if (!options.backupLocalBeatmaps) {
        const timestamp = getBackupTimestamp()
        const defaultFileName = options.backupByCollection
          ? `osu!backup_collections_${timestamp}.bbak`
          : `osu!backup_${timestamp}.bbak`
        const picked = await unwrap(commands.selectSaveBackupFile(defaultFileName)).catch(
          () => null
        )
        if (!picked) {
          return {
            success: false,
            count: 0,
            outputPath: '',
            error: 'cancelled'
          }
        }
        const res = await unwrap(
          commands.runUnifiedBackup({
            target: {
              mode: 'singleManifestFile',
              filePath: picked
            },
            sourceClient,
            includeBeatmaps: !!options.backupOnlineIds,
            backupOnlineIds: !!options.backupOnlineIds,
            backupLocalBeatmaps: false,
            packageAllBeatmaps: false,
            backupSelectedMapReplays: false,
            includeOrphanedAndExportedReplays: false,
            selectedSetIds: null,
            selectedSkinIds: null,
            includeCollections: !!options.backupByCollection,
            mergeCollectionNames,
            selectedCollectionKeys: selectedCollections
          })
        )
        return {
          success: true,
          count: res.summary.totalBeatmapsets,
          outputPath: res.summary.outputPath,
          warnings: res.warnings
        }
      }

      const pickedDir = await unwrap(
        commands.selectDirectory('Select Backup Output Folder')
      ).catch(() => null)
      if (!pickedDir) {
        return {
          success: false,
          count: 0,
          outputPath: '',
          error: 'cancelled'
        }
      }

      const res = await unwrap(
        commands.runUnifiedBackup({
          target: {
            mode: 'directoryBundle',
            parentDirectory: pickedDir
          },
          sourceClient,
          includeBeatmaps: true,
          backupOnlineIds: !!options.backupOnlineIds,
          backupLocalBeatmaps: true,
          packageAllBeatmaps: !!options.packageAllBeatmaps,
          backupSelectedMapReplays: false,
          includeOrphanedAndExportedReplays: false,
          selectedSetIds: null,
          selectedSkinIds: null,
          includeCollections: !!options.backupByCollection,
          mergeCollectionNames,
          selectedCollectionKeys: selectedCollections
        })
      )

      const skippedLocalCount = res.warnings.filter((w) => w.kind === 'beatmap_set').length
      const localResult: ExportDataResult['local'] = options.stable
        ? {
            count: res.summary.totalBeatmapsets,
            outputPath: res.summary.outputPath,
            skipped: {
              withBeatmapsetId: 0,
              withoutOsuFile: skippedLocalCount,
              withoutMatchingCollectionMd5: 0
            }
          }
        : undefined
      const localLazerResult: ExportDataResult['localLazer'] = options.lazer
        ? {
            count: res.summary.totalBeatmapsets,
            outputPath: res.summary.outputPath,
            skipped: {
              noExportableFiles: skippedLocalCount,
              totalMissingFiles: 0
            }
          }
        : undefined

      return {
        success: true,
        count: res.summary.totalBeatmapsets,
        outputPath: res.summary.outputPath,
        warnings: res.warnings,
        local: localResult,
        localLazer: localLazerResult
      }
    },
    onLocalExportProgress: (listener: (progress: LocalExportProgress) => void) =>
      subscribeTauriEvent(events.exportProgressEvent, (p) => {
        listener({
          current: p.current,
          total: p.total,
          percent: p.total > 0 ? (p.current / p.total) * 100 : 0,
          currentBeatmap: p.currentFilename
        })
      })
  }
}
