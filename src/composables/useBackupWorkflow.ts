import { ref, computed, watch, type Ref, type ComputedRef } from 'vue'
import { useI18n } from 'vue-i18n'
import type { LocalExportProgress, ExportEstimateResult } from '@/preload/electronApiTypes'
import { formatEstimateMessage } from '../utils/estimateFormatting'
import {
  loadBackupToggleState,
  saveBackupToggleState
} from './backup/useBackupPersistence'
import { useCollectionPreview } from './backup/useCollectionPreview'

export type CollectionItem = {
  key: string
  name: string
  source: 'stable' | 'lazer' | 'both'
  mapCount: number
  resolvedCount: number
  pendingCount: number
  apiNotFoundCount: number
  missingLocalCount: number
}

const PREVIEW_DEBOUNCE_MS = 200

export interface UseBackupWorkflowReturn {
  stableBackup: Ref<boolean>
  lazerBackup: Ref<boolean>
  backupOnlineIds: Ref<boolean>
  backupLocalBeatmaps: Ref<boolean>
  backupByCollection: Ref<boolean>
  mergeCollectionNames: Ref<boolean>
  collectionBackupOnlineIds: Ref<boolean>
  collectionBackupLocalBeatmaps: Ref<boolean>
  isExporting: Ref<boolean>
  isExportingCollections: Ref<boolean>
  localExportProgress: Ref<LocalExportProgress>
  isSyncing: Ref<boolean>
  isLoadingCollections: Ref<boolean>
  statusMessage: Ref<string>
  isSuccess: Ref<boolean>
  collectionStatusMessage: Ref<string>
  isCollectionSuccess: Ref<boolean>
  collections: Ref<CollectionItem[]>
  selectedCollectionKeys: Ref<string[]>
  collectionReadErrors: Ref<{ stable?: string; lazer?: string }>
  sortKey: Ref<'name' | 'maps' | 'source'>
  syncStatus: Ref<{
    pending: number
    resolved: number
    notFound: number
    failed: number
    missingLocal: number
  }>
  isEstimating: Ref<boolean>
  estimateMessage: Ref<string>
  estimateError: Ref<boolean>
  estimatePayload: Ref<ExportEstimateResult | null>
  isEstimatingCollections: Ref<boolean>
  collectionEstimateMessage: Ref<string>
  collectionEstimateError: Ref<boolean>
  canUseCollectionBackup: ComputedRef<boolean>
  canExport: ComputedRef<boolean>
  canExportCollections: ComputedRef<boolean>
  allCollectionsSelected: ComputedRef<boolean>
  isCollectionSelectionIndeterminate: ComputedRef<boolean>
  sortedCollections: ComputedRef<CollectionItem[]>
  syncCooldownRemainingSeconds: ComputedRef<number>
  isSyncCoolingDown: ComputedRef<boolean>
  canTriggerSync: ComputedRef<boolean>
  setSort: (key: 'name' | 'maps' | 'source') => void
  getSortIndicator: (key: 'name' | 'maps' | 'source') => string
  getSourceLabel: (source: CollectionItem['source']) => string
  toggleSelectAllCollections: (value: boolean | null) => void
  syncMissingNow: () => Promise<void>
  retryNotFoundNow: () => Promise<void>
  handleExport: () => Promise<void>
  handleCollectionExport: () => Promise<void>
  initialize: () => void
  teardown: () => void
}

export function useBackupWorkflow(): UseBackupWorkflowReturn {
  const { t } = useI18n()

  const stableBackup = ref(true)
  const lazerBackup = ref(false)
  const backupOnlineIds = ref(true)
  const backupLocalBeatmaps = ref(false)
  const backupByCollection = ref(false)
  const mergeCollectionNames = ref(true)
  const collectionBackupOnlineIds = ref(true)
  const collectionBackupLocalBeatmaps = ref(false)
  const isExporting = ref(false)
  const isExportingCollections = ref(false)
  const localExportProgress = ref<LocalExportProgress>({
    current: 0,
    total: 0,
    percent: 0,
    currentBeatmap: ''
  })
  let unsubscribeLocalExportProgress: (() => void) | null = null

  const statusMessage = ref('')
  const isSuccess = ref(false)
  const collectionStatusMessage = ref('')
  const isCollectionSuccess = ref(false)
  const isEstimating = ref(false)
  const estimateMessage = ref('')
  const estimateError = ref(false)
  const estimatePayload = ref<ExportEstimateResult | null>(null)
  const isEstimatingCollections = ref(false)
  const collectionEstimateMessage = ref('')
  const collectionEstimateError = ref(false)

  let estimateDebounceTimer: ReturnType<typeof setTimeout> | null = null
  let collectionEstimateDebounceTimer: ReturnType<typeof setTimeout> | null = null

  const isSourceSelected = computed(() => stableBackup.value || lazerBackup.value)
  const canExportLocalBeatmaps = computed(
    () => backupLocalBeatmaps.value && isSourceSelected.value
  )
  const isBackupContentSelected = computed(
    () => backupOnlineIds.value || canExportLocalBeatmaps.value
  )
  const canUseCollectionBackup = computed(
    () =>
      isSourceSelected.value &&
      (collectionBackupOnlineIds.value || collectionBackupLocalBeatmaps.value)
  )
  const canExport = computed(() => isSourceSelected.value && isBackupContentSelected.value)
  const mergeMode = computed<'merge' | 'split'>(() =>
    mergeCollectionNames.value ? 'merge' : 'split'
  )

  const refreshCollectionEstimate = async (): Promise<void> => {
    if (
      !isSourceSelected.value ||
      (!collectionBackupOnlineIds.value && !collectionBackupLocalBeatmaps.value) ||
      preview.selectedCollectionKeys.value.length === 0
    ) {
      collectionEstimateMessage.value = ''
      collectionEstimateError.value = false
      return
    }

    isEstimatingCollections.value = true
    collectionEstimateError.value = false
    try {
      const payload = await window.electronAPI.backup.estimate({
        stable: stableBackup.value,
        lazer: lazerBackup.value,
        backupOnlineIds: collectionBackupOnlineIds.value,
        backupLocalBeatmaps: collectionBackupLocalBeatmaps.value,
        backupByCollection: true,
        filterBeatmapsByCollections: true,
        collectionMergeMode: mergeMode.value,
        selectedCollections: [...preview.selectedCollectionKeys.value]
      })
      collectionEstimateMessage.value = formatEstimateMessage(
        {
          backupOnlineIds: collectionBackupOnlineIds.value,
          backupLocalBeatmaps: collectionBackupLocalBeatmaps.value,
          onlineCount: payload.count,
          estimatedBytes: payload.estimatedBytes,
          onlineBytes: payload.onlineBytes,
          localBytes: payload.localBytes,
          localCount: payload.localCount
        },
        t
      )
    } catch (error) {
      collectionEstimateError.value = true
      collectionEstimateMessage.value =
        error instanceof Error ? error.message : t('backup.estimateUnavailable')
    } finally {
      isEstimatingCollections.value = false
    }
  }

  const preview = useCollectionPreview({
    stableBackup,
    lazerBackup,
    isSourceSelected,
    mergeMode,
    t,
    onPreviewApplied: () => {
      void refreshCollectionEstimate()
    }
  })

  const canExportCollections = computed(() => {
    if (!isSourceSelected.value) return false
    if (!collectionBackupOnlineIds.value && !collectionBackupLocalBeatmaps.value) return false
    return preview.selectedCollectionKeys.value.length > 0
  })

  const refreshEstimate = async (): Promise<void> => {
    if (!isSourceSelected.value || !isBackupContentSelected.value) {
      estimatePayload.value = null
      estimateMessage.value = ''
      estimateError.value = false
      return
    }

    isEstimating.value = true
    estimateError.value = false
    try {
      const payload = await window.electronAPI.backup.estimate({
        stable: stableBackup.value,
        lazer: lazerBackup.value,
        backupOnlineIds: backupOnlineIds.value,
        backupLocalBeatmaps: backupLocalBeatmaps.value,
        backupByCollection: false
      })
      estimatePayload.value = payload
      estimateMessage.value = formatEstimateMessage(
        {
          backupOnlineIds: backupOnlineIds.value,
          backupLocalBeatmaps: backupLocalBeatmaps.value,
          onlineCount: payload.count,
          estimatedBytes: payload.estimatedBytes,
          onlineBytes: payload.onlineBytes,
          localBytes: payload.localBytes,
          localCount: payload.localCount
        },
        t
      )
    } catch (error) {
      estimatePayload.value = null
      estimateError.value = true
      estimateMessage.value =
        error instanceof Error ? error.message : t('backup.estimateUnavailable')
    } finally {
      isEstimating.value = false
    }
  }

  const scheduleRefreshEstimate = (): void => {
    if (estimateDebounceTimer) clearTimeout(estimateDebounceTimer)
    estimateDebounceTimer = setTimeout(() => {
      estimateDebounceTimer = null
      void refreshEstimate()
    }, PREVIEW_DEBOUNCE_MS)
  }

  const scheduleRefreshCollectionEstimate = (): void => {
    if (collectionEstimateDebounceTimer) clearTimeout(collectionEstimateDebounceTimer)
    collectionEstimateDebounceTimer = setTimeout(() => {
      collectionEstimateDebounceTimer = null
      void refreshCollectionEstimate()
    }, PREVIEW_DEBOUNCE_MS)
  }

  const toggleRefs = {
    stableBackup,
    lazerBackup,
    backupOnlineIds,
    backupLocalBeatmaps,
    backupByCollection,
    mergeCollectionNames,
    collectionBackupOnlineIds,
    collectionBackupLocalBeatmaps
  }

  watch(
    () => [
      stableBackup.value,
      lazerBackup.value,
      backupOnlineIds.value,
      backupLocalBeatmaps.value,
      backupByCollection.value,
      mergeCollectionNames.value,
      collectionBackupOnlineIds.value,
      collectionBackupLocalBeatmaps.value
    ],
    () => {
      saveBackupToggleState(toggleRefs)
    }
  )

  watch(
    () => [
      stableBackup.value,
      lazerBackup.value,
      backupOnlineIds.value,
      backupLocalBeatmaps.value
    ],
    () => {
      scheduleRefreshEstimate()
    }
  )

  watch(
    () => [
      stableBackup.value,
      lazerBackup.value,
      collectionBackupOnlineIds.value,
      collectionBackupLocalBeatmaps.value,
      mergeCollectionNames.value,
      preview.selectedCollectionKeys.value.length
    ],
    () => {
      scheduleRefreshCollectionEstimate()
    }
  )

  watch(
    () => [stableBackup.value, lazerBackup.value, mergeMode.value],
    ([stable, lazer, merge], [oldStable, oldLazer, oldMerge]) => {
      const sourceChanged = stable !== oldStable || lazer !== oldLazer
      if (!isSourceSelected.value || sourceChanged) {
        preview.collections.value = []
        preview.selectedCollectionKeys.value = []
      }
      if (!isSourceSelected.value) return
      const mergeOnlyChanged = !sourceChanged && merge !== oldMerge
      preview.scheduleCollectionPreviewLoad({
        immediate: preview.collections.value.length === 0 || mergeOnlyChanged,
        minLoadingMs: preview.collections.value.length === 0 || mergeOnlyChanged ? 0 : 400
      })
    }
  )

  const formatExportResponseMessage = (
    response: Awaited<ReturnType<typeof window.electronAPI.backup.export>>,
    includeOnline: boolean,
    byCollection: boolean
  ): string => {
    const onlineSuccessMessage =
      byCollection && response.stats
        ? t('backup.collection.successStats', {
            count: response.count,
            pending: response.stats.pendingSync,
            missing: response.stats.missingLocal,
            notFound: response.stats.apiNotFound
          })
        : t('backup.success', { count: response.count })
    let localMessage = ''
    if (response.local && response.localLazer) {
      localMessage = t('backup.combinedLocalSuccess', {
        stable: response.local.count,
        lazer: response.localLazer.count
      })
    } else if (response.local) {
      localMessage = t('backup.localSuccess', {
        count: response.local.count,
        source: t('backup.collection.sources.stable')
      })
    } else if (response.localLazer) {
      localMessage = t('backup.localSuccess', {
        count: response.localLazer.count,
        source: t('backup.collection.sources.lazer')
      })
    }
    const messageParts: string[] = []
    if (includeOnline) messageParts.push(onlineSuccessMessage)
    if (localMessage) messageParts.push(localMessage)
    return messageParts.join('. ')
  }

  const handleExport = async (): Promise<void> => {
    if (!canExport.value) return
    try {
      isExporting.value = true
      statusMessage.value = ''
      localExportProgress.value = { current: 0, total: 0, percent: 0, currentBeatmap: '' }

      const response = await window.electronAPI.backup.export({
        stable: stableBackup.value,
        lazer: lazerBackup.value,
        backupOnlineIds: backupOnlineIds.value,
        backupLocalBeatmaps: backupLocalBeatmaps.value,
        backupByCollection: false
      })

      if (!response?.success) {
        if (response?.error === 'cancelled') throw new Error('cancelled')
        throw new Error(response?.error || t('backup.error'))
      }

      isSuccess.value = true
      statusMessage.value = formatExportResponseMessage(response, backupOnlineIds.value, false)
    } catch (error: unknown) {
      isSuccess.value = false
      const msg = error instanceof Error ? error.message : t('backup.error')
      statusMessage.value = msg === 'cancelled' ? t('backup.cancelled') : msg
    } finally {
      isExporting.value = false
      localExportProgress.value = { current: 0, total: 0, percent: 0, currentBeatmap: '' }
    }
  }

  const handleCollectionExport = async (): Promise<void> => {
    if (!canExportCollections.value) return
    try {
      isExportingCollections.value = true
      collectionStatusMessage.value = ''
      localExportProgress.value = { current: 0, total: 0, percent: 0, currentBeatmap: '' }

      const response = await window.electronAPI.backup.export({
        stable: stableBackup.value,
        lazer: lazerBackup.value,
        backupOnlineIds: collectionBackupOnlineIds.value,
        backupLocalBeatmaps: collectionBackupLocalBeatmaps.value,
        backupByCollection: true,
        filterBeatmapsByCollections: true,
        collectionMergeMode: mergeMode.value,
        selectedCollections: [...preview.selectedCollectionKeys.value]
      })

      if (!response?.success) {
        if (response?.error === 'cancelled') throw new Error('cancelled')
        throw new Error(response?.error || t('backup.error'))
      }

      isCollectionSuccess.value = true
      collectionStatusMessage.value = formatExportResponseMessage(
        response,
        collectionBackupOnlineIds.value,
        true
      )
    } catch (error: unknown) {
      isCollectionSuccess.value = false
      const msg = error instanceof Error ? error.message : t('backup.error')
      collectionStatusMessage.value = msg === 'cancelled' ? t('backup.cancelled') : msg
    } finally {
      isExportingCollections.value = false
      localExportProgress.value = { current: 0, total: 0, percent: 0, currentBeatmap: '' }
    }
  }

  const initialize = (): void => {
    loadBackupToggleState(toggleRefs)
    preview.loadPreviewSnapshot()
    if (isSourceSelected.value) {
      preview.scheduleCollectionPreviewLoad({ immediate: true, minLoadingMs: 0 })
    }
    scheduleRefreshEstimate()
    scheduleRefreshCollectionEstimate()
    preview.updateCooldownTicker()
    unsubscribeLocalExportProgress = window.electronAPI.backup.onLocalExportProgress((progress) => {
      localExportProgress.value = progress
    })
  }

  const teardown = (): void => {
    if (estimateDebounceTimer) {
      clearTimeout(estimateDebounceTimer)
      estimateDebounceTimer = null
    }
    if (collectionEstimateDebounceTimer) {
      clearTimeout(collectionEstimateDebounceTimer)
      collectionEstimateDebounceTimer = null
    }
    preview.teardownPreview()
    if (unsubscribeLocalExportProgress) {
      unsubscribeLocalExportProgress()
      unsubscribeLocalExportProgress = null
    }
  }

  return {
    stableBackup,
    lazerBackup,
    backupOnlineIds,
    backupLocalBeatmaps,
    backupByCollection,
    mergeCollectionNames,
    collectionBackupOnlineIds,
    collectionBackupLocalBeatmaps,
    isExporting,
    isExportingCollections,
    localExportProgress,
    isSyncing: preview.isSyncing,
    isLoadingCollections: preview.isLoadingCollections,
    statusMessage,
    isSuccess,
    collectionStatusMessage,
    isCollectionSuccess,
    collections: preview.collections,
    selectedCollectionKeys: preview.selectedCollectionKeys,
    collectionReadErrors: preview.collectionReadErrors,
    sortKey: preview.sortKey,
    syncStatus: preview.syncStatus,
    isEstimating,
    estimateMessage,
    estimateError,
    estimatePayload,
    isEstimatingCollections,
    collectionEstimateMessage,
    collectionEstimateError,
    canUseCollectionBackup,
    canExport,
    canExportCollections,
    allCollectionsSelected: preview.allCollectionsSelected,
    isCollectionSelectionIndeterminate: preview.isCollectionSelectionIndeterminate,
    sortedCollections: preview.sortedCollections,
    syncCooldownRemainingSeconds: preview.syncCooldownRemainingSeconds,
    isSyncCoolingDown: preview.isSyncCoolingDown,
    canTriggerSync: preview.canTriggerSync,
    setSort: preview.setSort,
    getSortIndicator: preview.getSortIndicator,
    getSourceLabel: preview.getSourceLabel,
    toggleSelectAllCollections: preview.toggleSelectAllCollections,
    syncMissingNow: preview.syncMissingNow,
    retryNotFoundNow: preview.retryNotFoundNow,
    handleExport,
    handleCollectionExport,
    initialize,
    teardown
  }
}
