import { ref, computed, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { commands } from '@/bindings/tauri'
import { buildBeatmapFilterQuery, unwrap } from '@/bridge/mappers'
import { formatBytes } from '@/utils/estimateFormatting'
import type {
  ClientSourceType,
  UnifiedBackupRequest_Deserialize as UnifiedBackupRequest
} from '@/bindings/tauri'

/**
 * Packaging scope selector under the `.osz` toggle inside `BackupBeatmapsTab.vue` (`FR-03` / Q1).
 * Intentionally independent from the Basic (`UnifiedBackup`) tab state.
 */
export type BeatmapOszScope = 'offlineOnly' | 'allFiltered'

export interface UseBeatmapTabExportDeps {
  stableBackup: Ref<boolean>
  lazerBackup: Ref<boolean>
  backupOnlineIds: Ref<boolean>
  backupLocalBeatmaps: Ref<boolean>
  backupSelectedMapReplays: Ref<boolean>
  includeOrphanedAndExportedReplays: Ref<boolean>
  beatmapCount: Ref<number>
  buildFilterPayload: () => Record<string, unknown>
}

export interface BeatmapTabExportResult {
  success: boolean
  count: number
  outputPath: string
  warningCount: number
  cancelled?: boolean
  error?: string
}

export function useBeatmapTabExport(deps: UseBeatmapTabExportDeps) {
  const { t } = useI18n()

  const oszPackagingScope = ref<BeatmapOszScope>('offlineOnly')
  const filteredEstimateText = ref('')
  const filteredEstimateBytes = ref(0)
  const filteredPinnedCount = ref(0)
  const filteredPinnedBytes = ref(0)
  const filteredPinnedExtraBytes = ref(0)
  const isEstimatingFiltered = ref(false)
  const isExporting = ref(false)
  const isCancelling = ref(false)
  const exportPercent = ref<number | undefined>(undefined)
  const exportStageText = ref('')
  const exportItemName = ref('')
  const lastExportedPath = ref('')
  let estimateSeq = 0

  const isPackageAllFilteredOsz = computed(
    () => deps.backupLocalBeatmaps.value && oszPackagingScope.value === 'allFiltered'
  )

  const isBundleExport = computed(() =>
    Boolean(deps.backupLocalBeatmaps.value || deps.backupSelectedMapReplays.value)
  )

  const hasSelectedSource = computed(() => deps.stableBackup.value || deps.lazerBackup.value)
  const hasSelectedContent = computed(
    () =>
      deps.backupOnlineIds.value ||
      deps.backupLocalBeatmaps.value ||
      deps.backupSelectedMapReplays.value
  )

  const canExportFiltered = computed(
    () => hasSelectedSource.value && hasSelectedContent.value && deps.beatmapCount.value > 0
  )

  function resolveSourceClient(): ClientSourceType {
    if (deps.stableBackup.value && deps.lazerBackup.value) {
      return 'hybrid'
    }
    if (deps.lazerBackup.value) {
      return 'lazer'
    }
    return 'stable'
  }

  async function refreshFilteredEstimate(): Promise<void> {
    const seq = ++estimateSeq
    if (!hasSelectedSource.value || !hasSelectedContent.value || deps.beatmapCount.value === 0) {
      filteredEstimateBytes.value = 0
      filteredEstimateText.value = ''
      filteredPinnedCount.value = 0
      filteredPinnedBytes.value = 0
      filteredPinnedExtraBytes.value = 0
      isEstimatingFiltered.value = false
      return
    }

    isEstimatingFiltered.value = true
    try {
      const query = buildBeatmapFilterQuery(deps.buildFilterPayload())
      const setIds = await unwrap(commands.getFilteredBeatmapsetIds(query))
      if (seq !== estimateSeq) return

      if (setIds.length === 0) {
        filteredEstimateBytes.value = 0
        filteredEstimateText.value = ''
        filteredPinnedCount.value = 0
        filteredPinnedBytes.value = 0
        filteredPinnedExtraBytes.value = 0
        return
      }

      const estimate = await window.electronAPI.backup.estimate({
        stable: deps.stableBackup.value,
        lazer: deps.lazerBackup.value,
        backupOnlineIds: deps.backupOnlineIds.value,
        backupLocalBeatmaps: deps.backupLocalBeatmaps.value,
        packageAllBeatmaps: isPackageAllFilteredOsz.value,
        selectedSetIds: setIds,
        backupByCollection: false
      })
      if (seq !== estimateSeq) return

      if (deps.backupSelectedMapReplays.value) {
        try {
          const preview = await window.electronAPI.multiBackup.previewScoreScope?.({
            sourceClient: resolveSourceClient(),
            selectedSetIds: setIds,
            includeOrphanedAndExportedReplays: deps.includeOrphanedAndExportedReplays.value
          })
          if (seq !== estimateSeq) return
          if (preview) {
            filteredPinnedCount.value = preview.pinnedSetCount
            filteredPinnedBytes.value = preview.pinnedEstimatedBytes
            filteredPinnedExtraBytes.value =
              preview.pinnedExtraBytes ?? preview.pinnedEstimatedBytes
          } else {
            filteredPinnedCount.value = 0
            filteredPinnedBytes.value = 0
            filteredPinnedExtraBytes.value = 0
          }
        } catch {
          if (seq !== estimateSeq) return
          filteredPinnedCount.value = 0
          filteredPinnedBytes.value = 0
          filteredPinnedExtraBytes.value = 0
        }
      } else {
        filteredPinnedCount.value = 0
        filteredPinnedBytes.value = 0
        filteredPinnedExtraBytes.value = 0
      }

      let replayPinnedBytes = 0
      if (deps.backupSelectedMapReplays.value) {
        if (!deps.backupLocalBeatmaps.value) {
          replayPinnedBytes = filteredPinnedBytes.value
        } else if (!isPackageAllFilteredOsz.value) {
          replayPinnedBytes = filteredPinnedExtraBytes.value
        }
      }
      const totalBytes = estimate.estimatedBytes + replayPinnedBytes

      filteredEstimateBytes.value = totalBytes
      filteredEstimateText.value = t('backup.beatmaps.filteredEstimate', {
        size: formatBytes(totalBytes)
      })
    } catch {
      if (seq === estimateSeq) {
        filteredEstimateBytes.value = 0
        filteredEstimateText.value = ''
        filteredPinnedCount.value = 0
        filteredPinnedBytes.value = 0
        filteredPinnedExtraBytes.value = 0
      }
    } finally {
      if (seq === estimateSeq) {
        isEstimatingFiltered.value = false
      }
    }
  }

  async function executeFilteredExport(): Promise<BeatmapTabExportResult> {
    if (!canExportFiltered.value || isExporting.value) {
      return {
        success: false,
        count: 0,
        outputPath: '',
        warningCount: 0,
        cancelled: true
      }
    }

    isExporting.value = true
    exportPercent.value = undefined
    exportStageText.value = isBundleExport.value
      ? t('backup.bundle.exporting')
      : t('filter.results.exporting')
    exportItemName.value = isBundleExport.value ? '' : t('backup.unified.modeManifestDesc')
    isCancelling.value = false
    lastExportedPath.value = ''

    try {
      const payload = deps.buildFilterPayload()

      if (isBundleExport.value) {
        const targetDir = await window.electronAPI.system.selectDirectory()
        if (!targetDir) {
          return {
            success: false,
            count: 0,
            outputPath: '',
            warningCount: 0,
            cancelled: true
          }
        }

        const query = buildBeatmapFilterQuery(payload)
        const setIds = await unwrap(commands.getFilteredBeatmapsetIds(query))
        if (setIds.length === 0) {
          return {
            success: false,
            count: 0,
            outputPath: '',
            warningCount: 0,
            error: 'No beatmaps found to export'
          }
        }

        const request: UnifiedBackupRequest = {
          target: {
            mode: 'directoryBundle',
            parentDirectory: targetDir
          },
          sourceClient: resolveSourceClient(),
          includeBeatmaps: true,
          backupOnlineIds: deps.backupOnlineIds.value,
          backupLocalBeatmaps: deps.backupLocalBeatmaps.value,
          packageAllBeatmaps: isPackageAllFilteredOsz.value,
          backupSelectedMapReplays: deps.backupSelectedMapReplays.value,
          includeOrphanedAndExportedReplays: deps.includeOrphanedAndExportedReplays.value,
          selectedSetIds: setIds,
          selectedSkinIds: null,
          includeCollections: false,
          mergeCollectionNames: false,
          filterBeatmapsByCollections: false,
          selectedCollectionKeys: null
        }

        const result = await window.electronAPI.multiBackup.runUnified(request)
        const outPath = result.summary.outputPath || targetDir
        lastExportedPath.value = outPath
        return {
          success: true,
          count: result.summary.totalBeatmapsets,
          outputPath: outPath,
          warningCount: result.warnings.length
        }
      }

      const result = await window.electronAPI.database.exportFilteredBackup(payload)
      if (result.success) {
        const outPath = result.filePath || ''
        lastExportedPath.value = outPath
        return {
          success: true,
          count: result.count ?? 0,
          outputPath: outPath,
          warningCount: result.warnings?.length ?? 0
        }
      }

      return {
        success: false,
        count: 0,
        outputPath: '',
        warningCount: 0,
        cancelled: result.error === 'cancelled',
        error: result.error
      }
    } finally {
      isExporting.value = false
      isCancelling.value = false
      exportPercent.value = undefined
      exportStageText.value = ''
      exportItemName.value = ''
    }
  }

  return {
    oszPackagingScope,
    isPackageAllFilteredOsz,
    isBundleExport,
    filteredEstimateText,
    filteredEstimateBytes,
    filteredPinnedCount,
    filteredPinnedBytes,
    filteredPinnedExtraBytes,
    isEstimatingFiltered,
    isExporting,
    isCancelling,
    exportPercent,
    exportStageText,
    exportItemName,
    lastExportedPath,
    canExportFiltered,
    refreshFilteredEstimate,
    executeFilteredExport
  }
}
