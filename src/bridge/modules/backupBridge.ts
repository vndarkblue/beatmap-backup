import { commands, events } from '@/bindings/tauri'
import type { ClientSourceType, CollectionInfo, CollectionSource } from '@/bindings/tauri'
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
      const raw: CollectionInfo[] = []
      const errors: { stable?: string; lazer?: string } = {}
      for (const source of ['stable', 'lazer'] as const) {
        if (!options[source]) continue
        try {
          raw.push(...await unwrap(commands.getCollections(source as CollectionSource)))
        } catch (e) {
          errors[source] = e instanceof Error ? e.message : String(e)
        }
      }
      type Group = { name: string; source: CollectionPreviewItem['source']; maps: Set<string>; local: Set<string>; online: Set<string>; missing: Set<string>; pending: Set<string> }
      const groups = new Map<string, Group>()
      for (const c of raw) {
        const key = options.mergeMode === 'merge' ? c.name : `${c.source}:${c.name}`
        let g = groups.get(key)
        if (!g) {
          g = { name: c.name, source: c.source, maps: new Set(), local: new Set(), online: new Set(), missing: new Set(), pending: new Set() }
          groups.set(key, g)
        } else if (g.source !== c.source) g.source = 'both'
        const remote = new Set([...(c.resolvedOnlineMd5s ?? []), ...(c.notFoundMd5s ?? []), ...(c.pendingMd5s ?? [])])
        for (const m of c.md5List) { g.maps.add(m); if (!remote.has(m)) g.local.add(m) }
        for (const m of c.resolvedOnlineMd5s ?? []) g.online.add(m)
        for (const m of c.notFoundMd5s ?? []) g.missing.add(m)
        for (const m of c.pendingMd5s ?? []) g.pending.add(m)
      }
      const allResolved = new Set<string>(), allMissing = new Set<string>(), allPending = new Set<string>(), all404 = new Set<string>()
      const collections: CollectionPreviewItem[] = []
      for (const g of groups.values()) {
        const online = [...g.online].filter(m => !g.local.has(m))
        const notFound = [...g.missing].filter(m => !g.local.has(m) && !g.online.has(m))
        const pending = [...g.pending].filter(m => !g.local.has(m) && !g.online.has(m) && !g.missing.has(m))
        for (const m of [...g.local, ...online]) allResolved.add(m)
        for (const m of [...online, ...notFound, ...pending]) allMissing.add(m)
        for (const m of notFound) all404.add(m)
        for (const m of pending) allPending.add(m)
        collections.push({ key: `${g.source}:${g.name}`, name: g.name, source: g.source,
          mapCount: g.maps.size, resolvedCount: g.local.size + online.length,
          pendingCount: pending.length, apiNotFoundCount: notFound.length,
          missingLocalCount: online.length + notFound.length + pending.length })
      }
      return { success: true, collections, errors: Object.keys(errors).length ? errors : undefined,
        syncStatus: { pending: allPending.size, resolved: allResolved.size, notFound: all404.size,
          failed: 0, missingLocal: allMissing.size, lastRunAt: Date.now(), running: false } }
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

      const selectedCollections = options.backupByCollection ? (options.selectedCollections ?? null) : null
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
            includeBeatmaps: options.includeBeatmaps ?? !!options.backupOnlineIds,
            filterBeatmapsByCollections: options.filterBeatmapsByCollections ?? !!options.backupByCollection,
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
          includeBeatmaps: options.includeBeatmaps ?? true,
          filterBeatmapsByCollections: options.filterBeatmapsByCollections ?? !!options.backupByCollection,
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
      subscribeTauriEvent(events.multiBackupProgressEvent, (p) => {
        if (p.stage !== 'beatmaps') return
        listener({ current: p.current, total: p.total,
          percent: p.total > 0 ? (p.current / p.total) * 100 : 0, currentBeatmap: p.itemName })
      })
  }
}
