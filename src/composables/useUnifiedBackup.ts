import { ref, computed, watch, type Ref, type ComputedRef } from 'vue'
import { useI18n } from 'vue-i18n'
import type {
  BackupSkippedItem,
  ClientSourceType,
  SkinRecord,
  UnifiedBackupRequest_Deserialize as UnifiedBackupRequest
} from '@/bindings/tauri'
import type { ExportEstimateResult } from '@/preload/electronApiTypes'
import type { CollectionItem } from './useBackupWorkflow'

export function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B'
  const k = 1024
  const sizes = ['B', 'KB', 'MB', 'GB']
  const i = Math.floor(Math.log(bytes) / Math.log(k))
  return `${(bytes / Math.pow(k, i)).toFixed(1)} ${sizes[i]}`
}

export interface UseUnifiedBackupDeps {
  stableBackup: Ref<boolean>
  lazerBackup: Ref<boolean>
  backupOnlineIds: Ref<boolean>
  backupLocalBeatmaps: Ref<boolean>
  mergeCollectionNames: Ref<boolean>
  collections: Ref<CollectionItem[]>
  selectedCollectionKeys: Ref<string[]>
  isEstimating: Ref<boolean>
  estimatePayload: Ref<ExportEstimateResult | null>
}

export function useUnifiedBackup(deps: UseUnifiedBackupDeps) {
  const { t } = useI18n()

  const includeBeatmaps = ref(true)
  const includeSkins = ref(true)
  const includeScores = ref(true)
  const includeCollections = ref(true)
  const outputFormat = ref<'bundle' | 'manifest'>('bundle')
  const isLiteMode = computed(() => outputFormat.value === 'manifest')

  const includeOrphanedAndExportedReplays = ref(false)
  const pinnedCustomCount = ref(0)
  const totalScoresCount = ref(0)

  const allDiscoveredSkins = ref<SkinRecord[]>([])
  const selectedSkinIds = ref<string[]>([])
  const mergeDuplicateSkins = ref(true)
  const isLoadingSkins = ref(false)
  let skinsLoadSeq = 0

  const isUnifiedExporting = ref(false)
  const unifiedProgressPercent = ref(0)
  const unifiedStageText = ref('')
  const unifiedProgressItem = ref('')
  const unifiedSuccessMessage = ref('')
  const unifiedErrorMessage = ref('')
  const unifiedWarnings = ref<BackupSkippedItem[]>([])
  const lastExportedDir = ref('')

  const isStablePathValid = ref(false)
  const isLazerPathValid = ref(false)

  const canMergeDuplicates = computed(() =>
    Boolean(deps.stableBackup.value && deps.lazerBackup.value)
  )

  const activeSources = computed(() => ({
    stable: deps.stableBackup.value,
    lazer: deps.lazerBackup.value
  }))

  const displaySkins = computed<SkinRecord[]>(() => {
    if (!mergeDuplicateSkins.value || !canMergeDuplicates.value) {
      return allDiscoveredSkins.value
    }
    const map = new Map<string, SkinRecord>()
    for (const s of allDiscoveredSkins.value) {
      const key = s.name.trim().toLowerCase()
      const existing = map.get(key)
      if (!existing || (s.source === 'stable' && existing.source !== 'stable')) {
        map.set(key, s)
      }
    }
    return Array.from(map.values())
  })

  const totalSkinsCount = computed(() => displaySkins.value.length)

  const effectiveSelectedSkins = computed(() => {
    if (selectedSkinIds.value.length === 0) return []
    if (!mergeDuplicateSkins.value || !canMergeDuplicates.value) {
      const idSet = new Set(selectedSkinIds.value)
      return allDiscoveredSkins.value.filter((s) => idSet.has(s.id))
    }
    const selectedNameSet = new Set<string>()
    for (const s of allDiscoveredSkins.value) {
      if (selectedSkinIds.value.includes(s.id)) {
        selectedNameSet.add(s.name.trim().toLowerCase())
      }
    }
    return displaySkins.value.filter((s) => selectedNameSet.has(s.name.trim().toLowerCase()))
  })

  const effectiveSkinIds = computed(() => effectiveSelectedSkins.value.map((s) => s.id))
  const effectiveSkinCount = computed(() => effectiveSelectedSkins.value.length)
  const totalSkinsBytes = computed(() =>
    effectiveSelectedSkins.value.reduce((acc, s) => acc + s.totalBytes, 0)
  )

  const effectiveCollectionCount = computed(() => {
    const currentKeySet = new Set(deps.collections.value.map((c) => c.key))
    const validSelected = deps.selectedCollectionKeys.value.filter((k) => currentKeySet.has(k))
    if (validSelected.length > 0) return validSelected.length
    return deps.collections.value.length
  })

  const canRunUnifiedExport = computed(() => {
    const hasSource = deps.stableBackup.value || deps.lazerBackup.value
    if (isLiteMode.value) {
      return hasSource && (includeBeatmaps.value || includeCollections.value)
    }
    const hasAnyObject =
      includeBeatmaps.value || includeSkins.value || includeScores.value || includeCollections.value
    return hasSource && hasAnyObject
  })

  const beatmapEstimateText = computed(() => {
    if (!includeBeatmaps.value) return t('backup.unified.excluded')
    if (deps.isEstimating.value && !deps.estimatePayload.value) return '...'
    const parts: string[] = []
    const count = deps.estimatePayload.value?.count ?? 0
    const localCount = deps.estimatePayload.value?.localCount ?? 0
    const localBytes = deps.estimatePayload.value?.localBytes ?? 0

    if (deps.backupOnlineIds.value && count > 0) {
      parts.push(t('backup.unified.onlineEstimateCount', { count: count.toLocaleString() }))
    }
    if (!isLiteMode.value && deps.backupLocalBeatmaps.value && localCount > 0) {
      parts.push(
        t('backup.unified.localEstimateCount', {
          count: localCount.toLocaleString(),
          size: formatBytes(localBytes)
        })
      )
    }
    if (parts.length === 0) {
      if (!deps.backupOnlineIds.value && (!deps.backupLocalBeatmaps.value || isLiteMode.value)) {
        return t('backup.unified.noneSelected')
      }
      return t('backup.unified.empty')
    }
    return parts.join(' · ')
  })

  const skinEstimateText = computed(() => {
    if (!includeSkins.value) return t('backup.unified.excluded')
    if (effectiveSkinCount.value === 0) return t('backup.unified.noneSelected')
    return t('backup.unified.skinEstimateDetail', {
      count: effectiveSkinCount.value.toLocaleString(),
      size: formatBytes(totalSkinsBytes.value)
    })
  })

  const scoresEstimateText = computed(() => {
    if (!includeScores.value) return t('backup.unified.excluded')
    if (totalScoresCount.value === 0) return t('backup.unified.empty')
    if (pinnedCustomCount.value > 0) {
      return t('backup.unified.scoreEstimateWithPinned', {
        count: totalScoresCount.value.toLocaleString(),
        pinned: pinnedCustomCount.value.toLocaleString()
      })
    }
    return t('backup.unified.scoreEstimateSimple', {
      count: totalScoresCount.value.toLocaleString()
    })
  })

  const collectionsEstimateText = computed(() => {
    if (!includeCollections.value) return t('backup.unified.excluded')
    if (effectiveCollectionCount.value === 0) return t('backup.unified.noneSelected')
    return t('backup.unified.collectionEstimateDetail', {
      count: effectiveCollectionCount.value.toLocaleString()
    })
  })

  const isEstimatingTotal: ComputedRef<boolean> = computed(() => {
    const waitingBeatmaps =
      includeBeatmaps.value &&
      (deps.backupOnlineIds.value || (!isLiteMode.value && deps.backupLocalBeatmaps.value)) &&
      deps.isEstimating.value
    const waitingSkins = !isLiteMode.value && includeSkins.value && isLoadingSkins.value
    return waitingBeatmaps || waitingSkins
  })

  const totalEstimatedSizeText = computed(() => {
    let bytes = 0
    if (includeBeatmaps.value) {
      if (deps.backupOnlineIds.value) {
        bytes += deps.estimatePayload.value?.onlineBytes ?? 0
      }
      if (!isLiteMode.value && deps.backupLocalBeatmaps.value) {
        bytes += deps.estimatePayload.value?.localBytes ?? 0
      }
    }
    if (!isLiteMode.value && includeSkins.value) {
      bytes += totalSkinsBytes.value
    }
    if (bytes === 0) {
      return '< 1 MB'
    }
    return `~${formatBytes(bytes)}`
  })

  async function loadSkinsMetadata(): Promise<void> {
    const seq = ++skinsLoadSeq
    if (!deps.stableBackup.value && !deps.lazerBackup.value) {
      allDiscoveredSkins.value = []
      selectedSkinIds.value = []
      isLoadingSkins.value = false
      return
    }

    isLoadingSkins.value = true
    try {
      const settings = await window.electronAPI.settings.get()
      let list: SkinRecord[] = []
      if (deps.stableBackup.value && settings.osuStablePath) {
        try {
          const stableSkins = await window.electronAPI.multiBackup.scanSkins(
            'stable',
            settings.osuStablePath
          )
          list = list.concat(stableSkins)
        } catch {
          // ignore
        }
      }
      if (deps.lazerBackup.value && settings.osuLazerPath) {
        try {
          const lazerSkins = await window.electronAPI.multiBackup.scanSkins(
            'lazer',
            settings.osuLazerPath
          )
          list = list.concat(lazerSkins)
        } catch {
          // ignore
        }
      }
      if (seq !== skinsLoadSeq) return
      allDiscoveredSkins.value = list
      const activeIds = new Set(list.map((s) => s.id))
      selectedSkinIds.value = selectedSkinIds.value.filter((id) => activeIds.has(id))
      if (selectedSkinIds.value.length === 0) {
        selectedSkinIds.value = list.map((s) => s.id)
      }
    } catch {
      if (seq !== skinsLoadSeq) return
      allDiscoveredSkins.value = []
      selectedSkinIds.value = []
    } finally {
      if (seq === skinsLoadSeq) {
        isLoadingSkins.value = false
      }
    }
  }

  async function updateScoresAndReplays(): Promise<void> {
    try {
      const settings = await window.electronAPI.settings.get()
      let count = 0
      let pinned = 0
      if (deps.stableBackup.value && settings.osuStablePath) {
        try {
          const scores = await window.electronAPI.multiBackup.scanScores(
            'stable',
            settings.osuStablePath
          )
          count += scores.length
          pinned += scores.filter((s) => s.hasReplayFile).length
        } catch {
          // ignore scan error
        }
      }
      if (deps.lazerBackup.value && settings.osuLazerPath) {
        try {
          const scores = await window.electronAPI.multiBackup.scanScores(
            'lazer',
            settings.osuLazerPath
          )
          count += scores.length
          pinned += scores.filter((s) => s.hasReplayFile).length
        } catch {
          // ignore scan error
        }
      }
      pinnedCustomCount.value = pinned
      totalScoresCount.value = count
    } catch {
      pinnedCustomCount.value = 0
      totalScoresCount.value = 0
    }
  }

  watch(
    [deps.stableBackup, deps.lazerBackup],
    ([newS, newL], [oldS, oldL]) => {
      if (newS !== oldS || newL !== oldL) {
        void loadSkinsMetadata()
        void updateScoresAndReplays()
      }
    }
  )

  async function handleUnifiedExport(): Promise<void> {
    if (!canRunUnifiedExport.value) return

    unifiedSuccessMessage.value = ''
    unifiedErrorMessage.value = ''
    unifiedWarnings.value = []

    if (isLiteMode.value) {
      isUnifiedExporting.value = true
      unifiedStageText.value = t('backup.exporting')
      unifiedProgressPercent.value = 0

      try {
        const response = await window.electronAPI.backup.export({
          stable: deps.stableBackup.value,
          lazer: deps.lazerBackup.value,
          backupOnlineIds:
            (includeBeatmaps.value && deps.backupOnlineIds.value) || includeCollections.value,
          backupLocalBeatmaps: false,
          backupByCollection: includeCollections.value,
          selectedCollections:
            includeCollections.value && deps.selectedCollectionKeys.value.length > 0
              ? [...deps.selectedCollectionKeys.value]
              : undefined,
          collectionMergeMode:
            canMergeDuplicates.value && deps.mergeCollectionNames.value ? 'merge' : 'split'
        })

        if (!response.success) {
          if (response.error !== 'cancelled') {
            unifiedErrorMessage.value = response.error || t('backup.error')
          }
          return
        }

        lastExportedDir.value = response.outputPath
        unifiedWarnings.value = response.warnings ?? []
        unifiedSuccessMessage.value = t('backup.success', {
          count: response.count
        })
      } catch (err: unknown) {
        unifiedErrorMessage.value = err instanceof Error ? err.message : t('backup.error')
      } finally {
        isUnifiedExporting.value = false
      }
      return
    }

    isUnifiedExporting.value = true
    unifiedStageText.value = t('backup.bundle.exporting')
    unifiedProgressPercent.value = 0

    try {
      const targetDir = await window.electronAPI.system.selectDirectory()
      if (!targetDir) {
        isUnifiedExporting.value = false
        return
      }

      let sourceClient: ClientSourceType = 'stable'
      if (deps.stableBackup.value && deps.lazerBackup.value) {
        sourceClient = 'hybrid'
      } else if (deps.lazerBackup.value) {
        sourceClient = 'lazer'
      }

      const request: UnifiedBackupRequest = {
        target: {
          mode: 'directoryBundle',
          parentDirectory: targetDir
        },
        sourceClient,
        includeBeatmaps: includeBeatmaps.value,
        backupOnlineIds: deps.backupOnlineIds.value,
        backupLocalBeatmaps: deps.backupLocalBeatmaps.value,
        packageAllBeatmaps: false,
        backupSelectedMapReplays: includeScores.value,
        includeOrphanedAndExportedReplays: includeOrphanedAndExportedReplays.value,
        selectedSetIds: null,
        selectedSkinIds: includeSkins.value
          ? effectiveSkinIds.value.length > 0
            ? effectiveSkinIds.value
            : null
          : null,
        includeCollections: includeCollections.value,
        mergeCollectionNames: canMergeDuplicates.value ? deps.mergeCollectionNames.value : false,
        selectedCollectionKeys: includeCollections.value
          ? deps.selectedCollectionKeys.value.length > 0
            ? deps.selectedCollectionKeys.value
            : null
          : null
      }

      const result = await window.electronAPI.multiBackup.runUnified(request)
      lastExportedDir.value = result.summary.outputPath || targetDir
      unifiedWarnings.value = result.warnings ?? []
      unifiedSuccessMessage.value = t('backup.bundle.success', {
        path: lastExportedDir.value
      })
    } catch (err: unknown) {
      unifiedErrorMessage.value = err instanceof Error ? err.message : t('backup.error')
    } finally {
      isUnifiedExporting.value = false
    }
  }

  async function cancelUnifiedExport(): Promise<void> {
    try {
      await window.electronAPI.multiBackup.cancelExport()
    } catch {
      // ignore
    }
  }

  function openExportedFolder(): void {
    if (lastExportedDir.value) {
      void window.electronAPI.system.openPath(lastExportedDir.value)
    }
  }

  async function refreshPathValidity(): Promise<void> {
    try {
      const settings = await window.electronAPI.settings.get()
      isStablePathValid.value = !!settings.osuStablePath
      isLazerPathValid.value = !!settings.osuLazerPath
      if (!isStablePathValid.value) deps.stableBackup.value = false
      if (!isLazerPathValid.value) deps.lazerBackup.value = false
    } catch (err) {
      console.warn('Failed to load source paths:', err)
    }
  }

  function connectMultiProgress(): () => void {
    return window.electronAPI.multiBackup.onProgress((p) => {
      const percent = p.total > 0 ? Math.round((p.current / p.total) * 100) : 0
      unifiedProgressPercent.value = percent
      unifiedStageText.value =
        p.stage === 'sync'
          ? t('backup.unified.syncingSource')
          : `${p.stage.toUpperCase()}: ${p.current}/${p.total}`
      unifiedProgressItem.value = p.itemName
    })
  }

  return {
    includeBeatmaps,
    includeSkins,
    includeScores,
    includeCollections,
    outputFormat,
    isLiteMode,
    includeOrphanedAndExportedReplays,
    pinnedCustomCount,
    totalScoresCount,
    selectedSkinIds,
    mergeDuplicateSkins,
    isLoadingSkins,
    canMergeDuplicates,
    activeSources,
    totalSkinsCount,
    effectiveSkinCount,
    isUnifiedExporting,
    unifiedProgressPercent,
    unifiedStageText,
    unifiedProgressItem,
    unifiedSuccessMessage,
    unifiedErrorMessage,
    unifiedWarnings,
    lastExportedDir,
    effectiveCollectionCount,
    canRunUnifiedExport,
    beatmapEstimateText,
    skinEstimateText,
    scoresEstimateText,
    collectionsEstimateText,
    isEstimatingTotal,
    totalEstimatedSizeText,
    isStablePathValid,
    isLazerPathValid,
    loadSkinsMetadata,
    updateScoresAndReplays,
    handleUnifiedExport,
    cancelUnifiedExport,
    openExportedFolder,
    refreshPathValidity,
    connectMultiProgress
  }
}
